#!/usr/bin/env node

/**
 * goal-session-start.js — Devin CLI SessionStart hook port
 * Injects active goal context and starts time tracking.
 * Devin contract: stdout {"hookSpecificOutput": {"hookEventName": "SessionStart",
 * "additionalContext": "..."}} injects context; {} does nothing.
 */

const fs = require('fs')
const path = require('path')
const { execSync } = require('child_process')
const { loadConfig } = require('../scripts/goal-config')

const ROOT = process.cwd()
const SCRIPTS = path.resolve(__dirname, '..', 'scripts')

function runNode(script, args) {
  try {
    execSync(`node "${script}" ${args}`, { cwd: ROOT, encoding: 'utf8', timeout: 10000 })
  } catch (e) {
    process.stderr.write(`[goal-session-start] ${path.basename(script)}: ${e.message}\n`)
  }
}

function main() {
  try {
    fs.readFileSync(0, 'utf8')

    const config = loadConfig()
    if (!config.hooks.inject_goal_on_session_start || !config.active_goal) {
      process.stdout.write('{}')
      return
    }

    const timeScript = path.join(SCRIPTS, 'goal-time.js')
    if (config.time_tracking?.enabled !== false && fs.existsSync(timeScript)) {
      runNode(timeScript, `session-start "${config.active_goal}"`)
    }

    const statusScript = path.join(SCRIPTS, 'goal-status.js')
    if (!fs.existsSync(statusScript)) {
      process.stderr.write('[goal-session-start] goal-status.js not found\n')
      process.stdout.write('{}')
      return
    }

    let statusJson
    try {
      const out = execSync(`node "${statusScript}" "${config.active_goal}" --json`, {
        cwd: ROOT,
        encoding: 'utf8',
        timeout: 10000
      })
      statusJson = JSON.parse(out)
    } catch (e) {
      const out = (e.stdout || '').toString()
      if (out) {
        try {
          statusJson = JSON.parse(out)
        } catch (parseErr) {
          process.stderr.write(
            `[goal-session-start] Failed to parse goal-status: ${parseErr.message}\n`
          )
        }
      } else {
        process.stderr.write(`[goal-session-start] goal-status failed: ${e.message}\n`)
      }
    }

    if (!statusJson) {
      process.stdout.write('{}')
      return
    }

    const goalScripts = `${process.env.HOME}/.agents/skills/goal-mode/scripts`

    const policyLines = [
      '## Goal Execution Policy',
      `Mode: ${statusJson.execution_mode}`,
      `Session step budget: ${statusJson.max_steps_per_session}`,
      `Time budget: ${statusJson.elapsed_hours ?? '?'}h / ${statusJson.max_hours ?? '?'}h elapsed (remaining ${statusJson.remaining_hours ?? '?'}h)`
    ]

    if (statusJson.execution_mode === 'run_until_complete') {
      policyLines.push(
        'Rule: While should_continue=true AND time budget remains, the agent MUST loop worker→verifier without ending the turn after one step.'
      )
    }

    if (config.time_tracking?.log_activities !== false) {
      policyLines.push(
        `Time logging: after each step run \`node "${goalScripts}/goal-time.js" log <goal> --activity <type> --detail "<step>"\`.`
      )
    }

    const ctx = [
      '## Active Goal Mode Session',
      `Goal: ${statusJson.goal_id} (${statusJson.path})`,
      `Status: ${statusJson.status} | Iteration: ${statusJson.iteration}/${statusJson.max_iterations}`,
      statusJson.steps_remaining_in_phase != null
        ? `Steps remaining in phase: ${statusJson.steps_remaining_in_phase}`
        : '',
      statusJson.blocker ? `Blocker: ${statusJson.blocker}` : '',
      statusJson.over_time_budget
        ? 'WARNING: time budget exhausted — session should stop or user must extend max_hours.'
        : '',
      'Follow the goal-mode skill. Read GOAL.md before any work.',
      statusJson.should_continue && statusJson.resume_prompt
        ? `Resume: ${statusJson.resume_prompt}`
        : '',
      ...policyLines
    ]
      .filter(Boolean)
      .join('\n')

    process.stdout.write(
      JSON.stringify({
        hookSpecificOutput: { hookEventName: 'SessionStart', additionalContext: ctx }
      })
    )
  } catch (err) {
    process.stderr.write(`[goal-session-start] Unexpected error: ${err.message}\n`)
    process.stdout.write('{}')
  }
}

main()
