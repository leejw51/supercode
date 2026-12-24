# Supercode implementation plan

Build a coding agent that takes a task from a clean or partially edited working directory through implementation, debugging and independent verification. User instructions control scope and take precedence over project defaults. A proposed answer alone cannot establish that a coding goal is complete.

The [OpenCode comparison](docs/opencode-parity.md) defines the reference inventory and acceptance tests. This file tracks delivery. A row stays open until its failure paths and platform requirements are verified.

## Operating rules

- Work only in the explicitly selected project. Run autonomous tools under OS isolation, with private scratch space and read-only runtime dependencies. Refuse unsupported configurations. Preserve the user's existing edits.
- Persist goals, tool intent, results, review decisions and usage. Reconcile uncertain writes before retrying. Replan on failed checks and repeated attempts. Stop on user cancellation, a real blocker or a limit. Resume explicitly after restart.
- Keep model choice, credentials, workspace locations, transcripts, recordings, personal data, wallet data, generated artifacts and raw logs out of Git. Use synthetic fixtures, anonymous commit metadata and local checks before publication.
- Run deterministic tests first. Exercise installed local Ollama models in disposable projects. Never use paid credentials in CI. Defer the single authorized live cloud test until the full implementation and offline checks pass.
- Commit independently tested increments locally. Review file diffs and commit metadata before any public push.

## Phase 1 — Runtime and recovery

| ID | Delivered or under test | Remaining acceptance work |
| --- | --- | --- |
| A1 | Pinned goals, review loop, failed-check replanning and a Rust phonebook regression | Dependency-aware todos, mid-turn user steering and robust termination across models |
| A2 | SQLite recovery, stable call ID checks, unresolved-command protection and cancellation | Crash injection at every persistence boundary, nested job recovery |
| A3 | OpenAI event stream parser, Bash activity and optional output preview | Reconnection cursors and streaming across every provider |
| A4 | History compaction, adjustable byte threshold, overflow recovery, retained original messages | Model-specific limits, background summaries and child context accounting |
| A5 | Workspace file policy, optional network denial, Bash disable switch | Cross-platform isolation tests, permission prompts and revocation |
| A6 | Token and cost dashboard, per-task thresholds, atomic request counting, single-request cloud advice | Shared reservations across concurrent work and external services |
| A7 | Explicit scoped instructions, skills, command and agent profiles | Live reload, profile policy and initialization workflow |

## Phase 2 — Coding, collaboration and debugging

| ID | Starting point | Next acceptance gate |
| --- | --- | --- |
| B1 | Bash read, search and patch | Atomic stale-safe edits, unique matching and Unicode regression tests |
| B2 | Private Git trees with undo and redo | Isolated working copies, file-level review, conflict-safe merge and selective recovery |
| B3 | Parallel read-only reviewers and a single writer | Concurrent isolated coding agents, bounded cost, separate cancellation and result delivery |
| B4 | SQLite search, session switching and project memory | Fork at a message, private import/export and owner isolation |
| B5 | Foreground process groups, timeouts, cancellation and SSH terminals | Managed background jobs, live output, readiness, input and cleanup |
| B6 | Playwright test runner, traces and screenshot feedback | Browser interaction, page errors, control assertions, repair and replay |

## Later phases

- Phase 3 covers C1–C5. Extend local MCP, plugins and search, provider adapters, media workflows, remote execution and scheduled automation.
- Phase 4 covers D1–D3. Complete command discovery and review surfaces, editor protocols, SDKs, diagnostics, upgrades and rollback.

## Validation checkpoints

- Run `make test` for Rust unit and integration tests, mock inference, real compilation, interrupted work, database recovery and cancellation.
- Run `make test-browser` for the local console, dashboard, input methods and mock SSH.
- Run `make test-ollama` only with a locally installed test model. Verify the actual files and hidden edge cases outside the model conversation.
- Run the offline coverage check described in the comparison document when updating the reference. Module coverage alone cannot establish behavioral parity.
- Before closing each row, capture the test name and observable result here. Keep private inputs and machine-specific details out of the report.
