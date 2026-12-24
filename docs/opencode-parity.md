# OpenCode feature comparison and implementation plan

Reference revision `f75967e54b625a24c62559073c33ae483ab0ff00` of [OpenCode](https://github.com/anomalyco/opencode/tree/f75967e54b625a24c62559073c33ae483ab0ff00/packages). This is a source review. The reference includes experiments and optional plugins. Availability depends on configuration and platform. All rows below are open. Each describes a gap, including work left in features that already exist.

## First milestone

Reproduce a stuck coding task with a scripted provider and a real Rust compiler. Start with an empty temporary project and request a phonebook with add, search, delete and persistence. Simulate a silent inspection, premature “done”, a broken delete command, an interrupted write, then a restart. Require the CLI to show the current step and elapsed time, recover without repeating a completed edit, fix the failing check and prove persistence by launching the program twice. Run the generated Makefile targets when applicable. Use hidden acceptance tests outside the agent's working directory. Also test a real blocker, user cancellation and a depleted budget. No success message until the required checks pass.

Implement A1 and A2 first, then A3–A6. Use SQLite migrations and replay fixtures before adding concurrent writers. Enable B3 only after B2 and A5. Gate C1–C5 on A5. Keep Rust and Leptos, with Bash as the execution path wherever it provides the same behavior. Preserve explicit user instructions over project defaults.

### Implementation progress

- A1 started. Goal pinning, status, explicit resume and clear are wired to the SQLite journal. The scripted test `pinned_goal_survives_other_turn_and_dashboard_recovers_totals` reopens a blocked goal after a separate turn, rejects premature completion and checks one write. Dependency tracking and live steering remain open.
- A6 started. The web Dashboard shows cumulative task tokens and estimates from SQLite. Browser tests cover automatic refresh. Shared reservations and broader budget controls remain open.

## Comparison with Supercode

| Local code under `rust/src` | Existing behavior | Work remaining |
| --- | --- | --- |
| `loop_runner.rs`, `task.rs`, `main.rs` | Bash tool loop, checklist, verification, retry, replanning, buffered provider response | A1–A4, B1 |
| `journal.rs`, `store.rs`, `usage.rs`, `retry.rs` | SQLite history, follow-up recovery, estimates, optional limits | A2, A4, A6, B4 |
| `project.rs`, `harness.rs`, `agent.sb`, `shutdown.rs` | Local instructions, skill paths, temporary logs, macOS file policy, process group cancellation | A5, A7, B5 |
| `checkpoint.rs`, `workspace.rs`, `web.rs` | Edit-group recovery at ordinary Git roots, multiple sessions and manual dispatch | B2–B4, D1 |
| `loop_runner.rs`, `mcp.rs` | Two tool-free reviewers, one writer, explicit single-server stdio calls | B3, C1 |
| `generation.rs`, `images.rs`, `harness.rs` | Image support, screenshot feedback and project Playwright runs | B6, C4 |
| `provider.rs`, `remote.rs`, `terminal.rs`, `ssh.rs` | Five provider families, HTTP/3 client, terminal and SSH | C3, C5, D1–D3 |

## A · Reliable completion and recovery

| ID | Deliverable | Required regression test |
| --- | --- | --- |
| A1 | Persistent goal with acceptance criteria, todo dependencies, pause, resume, clear and evidence-based completion. Preserve new user instructions during a turn. | Reject premature success, revise the plan after failure, stop on a real blocker or repeated lack of progress. Restart paused goals without spending money. |
| A2 | Journal each tool intent, start, output, exit and result delivery by stable ID. Recover pending jobs, handle queued messages and cancel a whole tree. | Kill the process at each boundary. Reconcile uncertain side effects before retrying. Never silently replay a write or lose the next user message. |
| A3 | Stream public model text, tool status, stdout and stderr with heartbeats, idle deadlines, retry countdown and reconnect cursors. | Disconnect mid-JSON and mid-command. Never run partial arguments. Replay events once, show elapsed time and allow Ctrl+C/Z or UI cancellation throughout. |
| A4 | Model-aware context accounting, proactive and background compaction, child summaries, media limits, prompt caching and tool result retrieval. | Force multiple overflows. Retain user constraints, current diff, unresolved errors, call/result pairs and goal evidence. Bound repeated input size. |
| A5 | Scoped allow, ask and deny policies for files, shell, network, secrets, plugins and agents. Support structured questions, forms, saved decisions and revocation. | Test path traversal, symlinks, untrusted instructions, stale approvals and child escalation on each OS. Fail closed when isolation is unavailable. |
| A6 | Reserve shared token, request, elapsed-time and cost budgets across agents, retries, images and integrations. Track model rates, cached input, estimates and provider limits separately. | Race two jobs for the last reservation, restart and reconcile usage once. Show unknown prices or balances explicitly. No automatic paid fallback. |
| A7 | Layer scoped instructions inside the workspace, discover skill metadata on demand, support configurable agents, commands, plan/build transitions, initialization and review. | Verify nested precedence, user overrides, skill reload, read-only planning and prompt injection boundaries. Never scan unrelated user folders. |

## B · Coding and collaboration

| ID | Deliverable | Required regression test |
| --- | --- | --- |
| B1 | Structured file read, glob, grep, diff, write, edit and patch operations over Bash or Rust. Add stale-read detection, atomic changes, tool input repair, persistent directory and configurable formatter. | Reject ambiguous replacements and external modifications. Test Unicode, binary files, large logs, conflicting patches and formatter failure. |
| B2 | Worktree lifecycle, repository cache, Git and Mercurial adapters, session diffs, selective revert, redo and safe merge. | Isolate two branches. Preserve dirty files and staging. Preview conflicts and refuse destructive cleanup without consent. |
| B3 | Configurable specialist agents with independent contexts, tools, models, isolated writers, depth limits, resumable jobs, inbox, cross-session dispatch and interruption. | Run two child edits, cancel one, restart the parent and deliver each result once. Detect merge conflicts and enforce parent policy and budget. |
| B4 | Session search and indexing, fork at a message, move, transfer, archive, delete, import/export, titles, usage stats and project-scoped memory. | Round-trip attachments and history. Ensure a fork cannot mutate its parent or reveal another owner's data. Redact exports. |
| B5 | Persistent PTY, stdin, resize, detach, handoff, background services, readiness checks and completion notifications. | Run a dev server and debugger, reconnect, then cancel. Verify exit status, child cleanup and port release. |
| B6 | Stateful browser tools for tabs, frames, forms, dialogs, files, screenshots, console and network, tracing, CPU, heap and accessibility audits. | Drive a local app, reproduce broken controls, repair and replay. Assert visible outcomes, sanitize traces and restrict origins and uploads. |

## C · Extensibility and automation

| ID | Deliverable | Required regression test |
| --- | --- | --- |
| C1 | Multi-server MCP registry, stdio and remote transports, OAuth, discovery, model calls, resources, prompts, events, apps and reconnect. | Mock two servers with duplicate names, expired tokens, denied actions, disconnect and cancellation. Scope credentials per server. |
| C2 | Plugin lifecycle, hooks, custom tools, sandboxed Code Mode equivalent, searchable schemas, batch classification, web search and source retrieval. | Exercise plugin install, update, disable, crash recovery and removal offline. Enforce per-operation permissions, output limits and source attribution. |
| C3 | Provider adapters and catalog, variants, model capability checks, custom endpoints, account switching, credential refresh, quotas and provider-specific templates. | Inventory every reference provider adapter. Replay streaming, rate limits, invalid tool input and unsupported media with recorded synthetic fixtures. |
| C4 | Artifacts, blobs, references, image and video workflows, PDF, voice, file previews, external storage and design integrations. | Mock media jobs and storage adapters. Verify size limits, lineage, cancellation, retention and explicit consent for external transfers. |
| C5 | Scheduled and event-driven automations, remote machines, pairing, spaces, environments, SSH/WSL, file transfer, port forwarding and push notifications. | Test duplicate triggers, offline recovery, revoked pairing and isolation across machines. Keep desktop loopback-only by default. |

## D · Developer surfaces and operations

| ID | Deliverable | Required regression test |
| --- | --- | --- |
| D1 | TUI, web and desktop command palette, tabs, mentions, stash, side questions, timeline, review annotations, file tree, editor handoff, agent, model and context panels. | Run the same task on each surface. Check keyboard navigation, Korean IME, narrow layouts, themes, accessibility and state restoration. |
| D2 | ACP editor integration, versioned API, SDK, RPC, event subscriptions, headless structured output and service management. | Run contract fixtures for attach, prompt, permissions, cancellation, reconnect, compatibility and unsupported operations. |
| D3 | Config inspection and reload, migrations, feature flags, diagnostics, redacted logs, plugin startup, notifications, updates, uninstall and platform packaging. | Test clean install, offline upgrade, rollback and removal without deleting projects. Scan exported diagnostics and packages for synthetic secrets. |

## Coverage and release criteria

For each row, enumerate nested operations, modes, flags, plugin settings and platform restrictions from the pinned source and its tests. Record each as existing, partial, missing or verified with a local implementation path and reproducible test. Split newly discovered differences into follow-up items before closing the row. Include optional and experimental behavior. Track unavailable external services as blocked until tested. Do not claim full parity while an operation is unverified.

Use local generated fixtures and mock providers in CI. Keep private keys, personal sessions and live API credentials out of fixtures, reports and build artifacts. Run `make test` and the relevant browser, desktop and platform checks. Compare externally observable behavior and failure paths. A passing inventory check only confirms that the listed modules have owners in the plan.

### Reference inventory

Each line assigns direct entries under an OpenCode package directory to a primary row. A file and directory with the same stem share a row. The check strips the final .ts or .tsx extension. Nested APIs and modules outside these roots still require manual review. Recheck the reference diff when changing revisions, including changes inside existing files.

```text
core/src A1 session
core/src A2 database job kv state
core/src A3 bus event event-logger
core/src A4 shared-cache tool-output
core/src A5 console-access env-secret file-access form managed-policy permission
core/src A6 usage-limits
core/src A7 agent command instruction-discovery instructions skill
core/src B1 file-mutation file-retention file-write filesystem formatter ripgrep tool
core/src B2 git repository repository-cache snapshot vcs worktree
core/src B4 project workspace
core/src B5 persistent-pty pty shell
core/src B6 experimental
core/src C1 mcp
core/src C2 codemode plugin websearch
core/src C3 account aisdk aisdk-native aisdk-provider credential github-copilot identity model model-resolver model-retry models-dev oauth provider provider-packages provider-packages.generated variant
core/src C4 artifact blob-store generate image integration mime pdf reference video-generation voice
core/src C5 automation environment environments location location-activity location-lifecycle location-service-map location-services machine modal push space
core/src D2 rpc schema v1 wellknown
core/src D3 app config effect flag instance markdown.d util
core/src/session A1 prompt recent-text synthetic system-prompt
core/src/session A2 background-result background doorbell execution inbox interaction-settlement run-coordinator stop-tree runner
core/src/session A3 error event message-updater model-request model-transport to-session-error
core/src/session A4 asset blob compaction-background compaction-subagents compaction context-usage-classify context-usage context media-limit thinking-signature
core/src/session A6 stats usage
core/src/session A7 command cwd-instructions cwd-store cwd hook-message instruction-entry instruction-state instructions skill
core/src/session B2 diff revert
core/src/session B3 subagent-completion subagent-depth subagent-job
core/src/session B4 affinity environment generate history info message move projector schema search-build search-index search session sql store stored title transfer
core/src/session B5 shell
core/src/tool/plugin A1 todo
core/src/tool/plugin A2 cancel session-interrupt
core/src/tool/plugin A5 question
core/src/tool/plugin A7 skill
core/src/tool/plugin B1 cd edit file-diff glob grep patch read write
core/src/tool/plugin B3 cross-session subagent
core/src/tool/plugin B4 opencode session-search
core/src/tool/plugin B5 shell
core/src/tool/plugin C1 mcp-events mcp-resource
core/src/tool/plugin C2 classify codemode-agents.md codemode-agents codemode-worker websearch
core/src/tool/plugin C4 artifact image-generate media-model video-generate
core/src/tool/plugin C5 automation machine
core/src/plugin A1 goal plan
core/src/plugin A4 optimize warming
core/src/plugin A7 agent command skill source-directory system-prompt
core/src/plugin B1 tool-input-repair
core/src/plugin B2 vcs
core/src/plugin B4 fork-notice home-memory
core/src/plugin C1 mcp-codemode-defaults mcp-skill
core/src/plugin C2 hooks host identity instance internal module persistent promise sdk service supervisor websearch
core/src/plugin C3 models-dev provider
core/src/plugin D1 gui verbosity
core/src/plugin D3 update
server/src/handlers A2 job
server/src/handlers A3 event session-error
server/src/handlers A5 form permission
server/src/handlers A6 usage
server/src/handlers A7 agent command skill
server/src/handlers B1 fs
server/src/handlers B2 vcs worktree
server/src/handlers B4 message project session
server/src/handlers B5 persistent-pty-handoff persistent-pty pty-socket pty shell
server/src/handlers B6 experimental
server/src/handlers C1 mcp
server/src/handlers C2 plugin websearch
server/src/handlers C3 credential model provider
server/src/handlers C4 artifact blob generate integration media reference voice
server/src/handlers C5 automation location machine push space
server/src/handlers D2 rpc server
server/src/handlers D3 config debug flag migration
cli/src/commands/handlers B4 session stats
cli/src/commands/handlers C1 mcp
cli/src/commands/handlers C2 plugin
cli/src/commands/handlers C3 auth models
cli/src/commands/handlers C5 machine pair
cli/src/commands/handlers D1 default mini
cli/src/commands/handlers D2 acp api.test api run serve service
cli/src/commands/handlers D3 debug reload uninstall upgrade
desktop/features B3 subagents
desktop/features B4 history projects session-menu
desktop/features B5 terminal-surface
desktop/features B6 browser
desktop/features C1 mcp-apps mcp
desktop/features C4 dictation office
desktop/features C5 automations connect inbox notifications
desktop/features D1 annotations composer-input egg files find mentions narrow open-in panels restore review settings switcher tab-preview timeline-extras tips windows workspace-tools
desktop/features D3 cold-pack diag export-logs plugin-boot plugin-dormancy tick-cadence updater
desktop/plugins A1 goal
desktop/plugins A4 context
desktop/plugins A6 usage
desktop/plugins B5 terminal
desktop/plugins B6 browser
desktop/plugins C2 opencode.d plugin.schema.json tsconfig.json types
desktop/plugins C4 media microsoft-office sources
desktop/plugins C5 pairing ssh wsl
desktop/plugins D1 btw details file review rune-ui
desktop/plugins D3 debug updater
tui/src/feature-plugins D1 home prompt sidebar system
```

Run the offline inventory check from the Supercode root with a local OpenCode checkout. It reads Git tree names at the pinned revision. Supply a second argument such as `HEAD` to compare another local revision.

```sh
rustc --edition=2021 rust/scripts/check-parity.rs -o /tmp/supercode-check-parity
/tmp/supercode-check-parity /path/to/opencode
```
