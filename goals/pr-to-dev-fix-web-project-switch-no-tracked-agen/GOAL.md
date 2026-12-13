---
goal_id: pr-to-dev-fix-web-project-switch-no-tracked-agen
title: "PR to dev: fix web project switch 'no tracked agent' — keep iterating until all CI checks are green"
status: COMPLETE
planning_level: executing
iteration: 0
max_iterations: 50
current_phase: 0
phases_total: 2
started_at: 2026-10-10T04:00:00Z
last_evaluation: null
blocker: null
active_step: null
execution_mode: null
last_memory_checkpoint: 0
max_hours: null
---

# GOAL: PR to dev — project-switch fix green on CI

## Objective

Land the project-switch "no tracked agent" fix on `dev` via a PR, iterating until every required CI check passes.

## Completion Criteria (ALL must be satisfied)

- [x] C1: PR opened against `dev` containing only the 7 fix files (lifecycle.rs, projects.rs, ws/tests.rs, core.test.ts, acp-store/index.ts, session.ts, web-projects.types.ts) — goal-mode infra files (.cursor/, .devin/, goals/) NOT committed
- [x] C2: All PR checks green: `gh pr checks` reports no pending/failing checks (PR Validation: title + body; Lint/Typecheck/Test; Rust Checks incl. clippy -D warnings; Standalone Server Build; Windows Smoke; Tauri Frontend Build; Security Scans as applicable)
- [x] C3: Code review bots (CodeRabbit/Claude) findings addressed or technically rebutted

## Evidence Required

| Criterion | Verification command | Evidence location |
|-----------|---------------------|-------------------|
| C1 | `gh pr view --json files` | Progress log |
| C2 | `gh pr checks` | Progress log |
| C3 | `gh pr view --comments` / review API | Progress log |

## Master Plan

| Phase | Name | Status | Plan file | Exit criterion |
|-------|------|--------|-----------|----------------|
| 0 | Commit + PR open | done | inline | PR #983 opened, only fix files changed |
| 1 | Green CI | in_progress | inline | `gh pr checks` all pass; review findings addressed |

## Progress Log

### Iteration 0 — created

- **Action**: Goal scaffolded; local verification already green (cargo test ws:: 124/124, vitest 28/28, clippy, tsc, biome)
- **Status**: ACTIVE
- **Next steps**: full local suite → branch/commit/push → PR → watch checks

### Iteration 1 — PR opened

- **Action**: Full local suite green — `bun run ci`, `bun run typecheck`, `bun run test` (7081), `bun run test:shell` (34), `cargo clippy --all-targets -D warnings`, `cargo test` (1578; needed `ulimit -n 65536`, default 1024 exhausted fds). Committed 7 files on `fix/web-switch-no-tracked-agent` (6ba7e863), pushed, opened PR #983 → dev. Fast checks already green (title, body, web build, secrets, dep review).
- **Status**: ACTIVE — phase 1
- **Next steps**: watch `gh pr checks 983` — Rust Checks / Lint,Typecheck,Test / Windows Smoke / Standalone Server Build / CodeQL / CodeRabbit pending.

### Iteration 2 — CodeRabbit findings addressed

- **Action**: CodeRabbit posted 4 actionable comments, all valid: (1) non-atomic tracker compare+clear in lifecycle.rs → guard now held through both clears (block scope; MutexGuard !Send across await); (2) stale-guard ordering in index.ts → guard moved before no-agent fallback; (3) focused-session metadata inheritance → only when previousSessionId absent or matches pointer; (4) local agentId preferred over server's → reordered to `event/outcome.agentId` first. Added 3 regression tests (31/31 core.test.ts green). Fixed a `Send` compile error (block-scoped guard). Pushed 257c2eef.
- **Status**: ACTIVE — phase 1, CI re-running on new commit.

### Iteration 3 — COMPLETE

- **Action**: Full CI green on 257c2eef (run 38018422876, synchronize): Lint/Typecheck/Test, Rust Checks, Standalone Server Build, Rust Windows Smoke Check, Verify Tauri Frontend Build, Web Client Build, CodeQL ×3, dep review, secret scan, title+body validators — all SUCCESS. CodeRabbit re-review passed with no new findings. `mergeable: MERGEABLE`, `mergeStateStatus: CLEAN`. (Heavy jobs SKIPPED on the parallel `edited`-event run by workflow design; neutral for required checks.)
- **Status**: COMPLETE
- **Note**: repo policy requires human approval of the diff before merge — PR left unmerged for user.
