#!/usr/bin/env node

/**
 * goal-stop-continue.js — Devin CLI Stop hook port
 * Auto-continues goal iterations by blocking the stop and injecting a resume prompt.
 * Devin contract: stdout {"decision": "block", "reason": "..."} prevents stopping;
 * anything else (or {}) allows the turn to end.
 * stdin: Devin hook payload { session_id, prompt_id, stop_hook_active, ... }
 *
 * Loop cap: Devin has no built-in loop_limit, so we count blocks per prompt_id in
 * .devin/.goal-stop-count (a new user prompt rotates prompt_id and resets the count).
 */

const fs = require('fs')
const path = require('path')
const { execSync } = require('child_process')
const {
  loadConfig,
  buildStopHookTail,
  getRecommendedLoopLimit,
  getMaxContinueLoops
} = require('../scripts/goal-config')

const ROOT = process.cwd()
const SCRIPTS = path.resolve(__dirname, '..', 'scripts')
const COUNT_FILE = path.join(ROOT, '.devin', '.goal-stop-count')

function runNodeCapture(script, args) {
  try {
    return execSync(`node "${script}" ${args}`, { cwd: ROOT, encoding: 'utf8', timeout: 15000 })
  } catch (e) {
    const out = (e.stdout || '').toString()
    if (out) return out
    process.stderr.write(`[goal-stop-continue] ${path.basename(script)}: ${e.message}\n`)
    return null
  }
}

function formatDuration(ms) {
  if (!ms) return '0s'
  const sec = Math.floor(ms / 1000)
  const h = Math.floor(sec / 3600)
  const m = Math.floor((sec % 3600) / 60)
  const s = sec % 60
  if (h > 0) return `${h}h ${m}m`
  if (m > 0) return `${m}m ${s}s`
  return `${s}s`
}

function buildTimeSummary(status) {
  const lines = [
    '## Session time summary',
    `Elapsed: ${status.elapsed_hours ?? '?'}h / ${status.max_hours ?? '?'}h (remaining ${status.remaining_hours ?? '?'}h)`,
    `Sessions recorded: ${status.time_sessions_count ?? 0}`
  ]
  const byAct = status.time_by_activity_ms
  if (byAct) {
    const entries = Object.entries(byAct)
      .filter(([, ms]) => ms > 0)
      .sort((a, b) => b[1] - a[1])
    if (entries.length > 0) {
      lines.push('By activity:')
      for (const [act, ms] of entries) {
        lines.push(`  - ${act}: ${formatDuration(ms)}`)
      }
    }
  }
  return lines.join('\n')
}

function readCount(promptId) {
  try {
    const data = JSON.parse(fs.readFileSync(COUNT_FILE, 'utf8'))
    if (data.prompt_id === promptId) return data.count || 0
  } catch {
    /* missing/corrupt file -> fresh count */
  }
  return 0
}

function writeCount(promptId, count) {
  try {
    fs.mkdirSync(path.dirname(COUNT_FILE), { recursive: true })
    fs.writeFileSync(COUNT_FILE, JSON.stringify({ prompt_id: promptId, count }))
  } catch {
    /* non-fatal */
  }
}

function main() {
  try {
    const input = JSON.parse(fs.readFileSync(0, 'utf8') || '{}')
    const promptId = input.prompt_id || 'unknown'

    const config = loadConfig()
    const timeScript = path.join(SCRIPTS, 'goal-time.js')
    const statusScript = path.join(SCRIPTS, 'goal-status.js')

    if (!config.hooks.auto_continue_on_stop || !config.active_goal) {
      if (
        config.time_tracking?.enabled !== false &&
        config.active_goal &&
        fs.existsSync(timeScript)
      ) {
        runNodeCapture(timeScript, `session-end "${config.active_goal}" --reason terminal`)
        if (config.time_tracking?.report_on_session_end !== false) {
          runNodeCapture(timeScript, `report "${config.active_goal}"`)
        }
      }
      process.stdout.write('{}')
      return
    }

    // Loop cap (Devin has no host-side limit like Cursor's loop_limit)
    const cap = Math.min(getRecommendedLoopLimit(config), getMaxContinueLoops(config) || 72)
    const count = readCount(promptId)
    if (count >= cap) {
      process.stderr.write(
        `[goal-stop-continue] Loop cap reached (${count}/${cap}) for this prompt — allowing stop. ` +
          `Raise hooks.max_continue_loops in .cursor/goal.config.yml or send "/goal resume" to continue.\n`
      )
      process.stdout.write('{}')
      return
    }

    if (!fs.existsSync(statusScript)) {
      process.stderr.write('[goal-stop-continue] goal-status.js not found\n')
      process.stdout.write('{}')
      return
    }

    let status
    try {
      const out = execSync(`node "${statusScript}" "${config.active_goal}" --json`, {
        cwd: ROOT,
        encoding: 'utf8',
        timeout: 10000
      })
      status = JSON.parse(out)
    } catch (e) {
      const out = (e.stdout || '').toString()
      if (out) {
        try {
          status = JSON.parse(out)
        } catch (parseErr) {
          process.stderr.write(
            `[goal-stop-continue] Failed to parse goal-status output: ${parseErr.message}\n`
          )
        }
      } else {
        process.stderr.write(`[goal-stop-continue] goal-status failed: ${e.message}\n`)
      }
    }

    const endReason = status?.should_continue
      ? 'continue'
      : status?.over_time_budget
        ? 'budget'
        : 'terminal'
    if (config.time_tracking?.enabled !== false && fs.existsSync(timeScript)) {
      runNodeCapture(timeScript, `session-end "${config.active_goal}" --reason ${endReason}`)
    }

    const isTerminal = !status || !status.should_continue
    if (
      isTerminal &&
      config.time_tracking?.report_on_terminal !== false &&
      fs.existsSync(timeScript)
    ) {
      const reportOut = runNodeCapture(timeScript, `report "${config.active_goal}"`)
      if (reportOut) {
        try {
          const parsed = JSON.parse(reportOut)
          if (parsed.path)
            process.stderr.write(`[goal-stop-continue] Time report: ${parsed.path}\n`)
        } catch {
          /* ignore */
        }
      }
    }

    if (!status || !status.should_continue || !status.resume_prompt) {
      if (status) {
        process.stderr.write(`[goal-stop-continue] Session ended.\n${buildTimeSummary(status)}\n`)
        process.stderr.write(
          '[goal-stop-continue] Full report: goals/{id}/SESSION_TIME_REPORT.md\n'
        )
      }
      process.stdout.write('{}')
      return
    }

    writeCount(promptId, count + 1)

    const msg = [
      '[Goal Mode auto-continue]',
      status.resume_prompt,
      buildStopHookTail(status),
      buildTimeSummary(status),
      `Time budget remaining: ${status.remaining_hours ?? '?'}h — continue until COMPLETE, BLOCKED, FAILED, or budget exhausted. (auto-continue ${count + 1}/${cap})`
    ].join('\n')

    process.stdout.write(JSON.stringify({ decision: 'block', reason: msg }))
  } catch (err) {
    process.stderr.write(`[goal-stop-continue] Unexpected error: ${err.message}\n`)
    process.stdout.write('{}')
  }
}

main()
