#!/usr/bin/env node

/**
 * setup.js — Goal Mode project bootstrap for Devin CLI
 * Usage: node ~/.agents/skills/goal-mode/devin/setup.js [project-root] [--json]
 *
 * 1. Runs upstream goal-bootstrap.js (writes .cursor/goal.config.yml, project
 *    skill copy, templates, goals/ — the goal-mode scripts read .cursor/goal.config.yml)
 * 2. Installs Devin hooks into .devin/hooks.v1.json (merged, idempotent):
 *    - SessionStart -> inject active goal context
 *    - Stop         -> auto-continue while goal status is ACTIVE/CONTINUE
 */

const fs = require('fs')
const path = require('path')
const { execSync } = require('child_process')

const DEVIN_DIR = __dirname
const SCRIPTS = path.resolve(DEVIN_DIR, '..', 'scripts')
const BOOTSTRAP = path.join(SCRIPTS, 'goal-bootstrap.js')
const STOP_HOOK = `node "${path.join(DEVIN_DIR, 'goal-stop-continue.js')}"`
const SESSION_HOOK = `node "${path.join(DEVIN_DIR, 'goal-session-start.js')}"`

function main() {
  const args = process.argv.slice(2)
  const jsonOut = args.includes('--json')
  const projectRoot = path.resolve(args.find((a) => !a.startsWith('--')) || process.cwd())
  const results = []

  // 1. Upstream bootstrap (idempotent)
  try {
    const out = execSync(`node "${BOOTSTRAP}" "${projectRoot}" --json`, {
      cwd: projectRoot,
      encoding: 'utf8',
      timeout: 30000
    })
    results.push({ step: 'upstream-bootstrap', status: 'ok', output: out.trim() })
  } catch (e) {
    results.push({
      step: 'upstream-bootstrap',
      status: 'error',
      output: (e.stdout || '').toString(),
      error: e.message
    })
  }

  // 2. Install Devin hooks
  const devinDir = path.join(projectRoot, '.devin')
  const hooksFile = path.join(devinDir, 'hooks.v1.json')

  let hooks = {}
  if (fs.existsSync(hooksFile)) {
    try {
      hooks = JSON.parse(fs.readFileSync(hooksFile, 'utf8'))
    } catch (e) {
      const backup = hooksFile + '.bak'
      fs.copyFileSync(hooksFile, backup)
      results.push({ step: 'devin-hooks', status: 'backed_up_invalid_json', path: backup })
      hooks = {}
    }
  }

  const hasCommand = (event, cmd) =>
    Array.isArray(hooks[event]) &&
    hooks[event].some(
      (entry) => Array.isArray(entry.hooks) && entry.hooks.some((h) => h.command === cmd)
    )

  let changed = false
  for (const [event, cmd] of [
    ['SessionStart', SESSION_HOOK],
    ['Stop', STOP_HOOK]
  ]) {
    if (!hasCommand(event, cmd)) {
      hooks[event] = hooks[event] || []
      hooks[event].push({ hooks: [{ type: 'command', command: cmd }] })
      changed = true
    }
  }

  if (changed || !fs.existsSync(hooksFile)) {
    fs.mkdirSync(devinDir, { recursive: true })
    fs.writeFileSync(hooksFile, JSON.stringify(hooks, null, 2) + '\n')
    results.push({ step: 'devin-hooks', status: 'installed', path: hooksFile })
  } else {
    results.push({ step: 'devin-hooks', status: 'exists', path: hooksFile })
  }

  const summary = {
    ok: results.every((r) => r.status !== 'error'),
    project: projectRoot,
    config: path.join(projectRoot, '.cursor', 'goal.config.yml'),
    hooks: hooksFile,
    results
  }

  if (jsonOut) {
    console.log(JSON.stringify(summary, null, 2))
  } else {
    console.log(`Goal Mode (Devin) setup for ${projectRoot}`)
    for (const r of results) console.log(`  ${r.step}: ${r.status}`)
    console.log(`\nNext: /goal <objective>`)
  }
}

main()
