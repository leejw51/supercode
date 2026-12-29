# Supercode · On-device autonomous coding agent

Supercode takes a task from a selected folder through implementation, debugging and verification. Use Bash for tools that already exist, including Git, Make, compilers, debuggers and Playwright. Rust owns the state that must survive a failed command, cancellation or restart. Leptos exposes that state in the browser and desktop app.

The [feature inventory](docs/features.md) defines acceptance tests for 21 workstreams. All remain open for at least one scenario. The offline inventory check maps 350 in-scope module names across nine roots. This measures planning coverage only.

## Super mode design

Give the model maximum freedom within the user's permissions. Keep the harness small and shared across local Bash and Bash over SSH. The model chooses the relevant projects, tools, commands, implementation strategy and verification steps from the goal and available context. The harness supplies execution, history, cancellation, resource limits and permission enforcement. Preserve explicit targets, workspace isolation and credential protection.

## Agent performance and reliability

- [x] Keep full SQLite history per session and SSH node. Compare overlapping plain cat and sed reads in the model request. Refresh the source before comparing so manual changes are visible.
- [x] Accept batched Glimmer actions. Execute in order and check each command separately. Stop the batch on failure and preserve the tool response IDs.
- [x] Detect repeated diagnostics and guide repair. Request an early summary for verified web builds while retaining final review. Skip redundant follow-up checks for recognized run-only launches.
- [x] Bound concurrent Glimmer inference to two requests per process. Release the slot while Bash or SSH works. Keep automatic advice gated by repeated difficulty and cloud settings.
- [x] Persist an offline Cargo home inside each SSH project. Never mount the host Cargo home or its credentials. A fresh offline node still needs vendored dependencies or an available system library.
- [x] Show completed AI, queue and command times, usage, cached input share and repeats for the latest turn per worker. Cache share uses provider token counts. Master planning and browser overhead are outside worker totals.
- [ ] Benchmark multiple fresh and warm runs per workflow. Track correct browser submissions and data after restart separately from agent completion. Measure four-node throughput and queue delay before changing concurrency defaults.

### Shared coding engine

- [x] Route local sessions, SSH assignments and Quick Start through the same turn, model tool schema, history compaction, repair, verification and completion loop. Quick Start supplies exercise prompts only. Bundled solutions are test fixtures.
- [x] Keep project reads and command execution behind the workspace interface. Never use controller paths for SSH edits. Expose the actual sandbox capabilities, including network, managed services and host file access. A successful offline handler check does not demonstrate browser operation.
- [x] Replay the same seven model responses over local Bash and isolated OpenSSH. Compare commands, tool schema, review steps and generated files. Keep the elapsed times diagnostic, without a CI speed threshold.
- [x] Skip planning for one SSH node. For multiple candidates let the selected model match the request to project inventory and recent assignment history by GUID. Preserve explicit targets.
- [ ] Repeat the full Rust and SQLite web benchmark with multiple samples. Compare browser submissions after restart, retry counts and inference time separately from SSH overhead.

### Single-node quiz after shared execution changes

One local Glimmer run per path with Advisor disabled. WebKit submission to completion took 291.8 s locally (24 calls) and 243.2 s over isolated loopback SSH (17 calls). Before bypassing single-node planning, SSH took 533.6 s (33 calls including planning). Generated implementations differed. Both scored 5/5, 0/5 and 2/5 with SQLite persistence after restart. The SSH app passed in Chromium but WebKit navigation sometimes timed out.

OpenAI GPT-6.2-sol ran the same Rust and SQLite quiz prompt once per path. Times cover WebKit submission through agent completion. The separate browser checks are excluded.

| Mode | Elapsed | AI time | Bash time | Calls | Tokens | Estimated USD |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Vibe Coding | 122.6 s | 105.1 s | 16.0 s | 14 | 142,788 | 0.265 |
| Vibe Shell (loopback SSH) | 111.1 s | 105.9 s | 3.9 s | 9 | 87,529 | 0.174 |

Both generated apps scored 3/3, 0/3 and 1/3 in Chromium and WebKit and retained all attempts after restart. The browser checks used isolated local copies, including a separate offline build of the SSH project. Different implementations and single samples limit conclusions about relative speed.

### Earlier single-node quiz benchmark

One fresh WebKit run per mode with local Glimmer and cloud advice disabled. Time to UI completion was 291 s for local Bash (17 model calls, 268 s inference, 22 s Bash) and about 667 s for isolated loopback SSH (42 worker calls, 652 s inference, 9 s commands). The SSH run includes a rejected command and retries. The generated apps used different stacks. This is a diagnostic sample, not a throughput guarantee.

- Local scoring and SQLite restart checks passed. SSH handler tests passed but an independent WebKit POST lost its connection. The generated server stopped reading at the header boundary.
- [ ] Verify split HTTP requests through an in-memory transport in offline mode and distinguish handler-only results from browser coverage. Repeat both runs after the new database path and HTTP guidance.

## Glimmer implementation and verification

- Glimmer keeps recent calls, failure diagnostics and tool IDs. Older successful large writes are shortened in the model request. SQLite retains the full records.
- For a full-stack web implementation, require a successful HTML response or browser assertion after the final edit. Reject plain text in the browser probe. Check the actual workflow separately. Missing evidence triggers targeted retries and can trigger an enabled Advisor.
- In a disposable Rust and SQLite quiz project, the local model completed in 221 seconds with 14 calls and 144,472 tokens. Three generated tests passed. Mobile WebKit submitted four answers and SQLite retained the score after restart. The earlier run used 29 calls in 303 seconds and returned plain text.
- Local Mac benchmark commands stay outside CI. `make benchai` uses Glimmer over Bash and SSH. `make compareai` runs the same generated repository and hidden checks in three CLI modes. It requires an exported OpenAI key. The hybrid case uses a temporary private settings file. The USD 0.05 estimate check runs before requests and cannot cap the final response cost.

| Single run on the 1,028-file fixture | Calls | Tokens | Seconds | Estimated USD |
| --- | ---: | ---: | ---: | ---: |
| Glimmer via Bash | 5 | 19,623 | 17.8 | 0 |
| Glimmer via isolated SSH | 5 | 24,142 | 23.0 | 0 |
| CLI Glimmer | 5 | 20,363 | 22.1 | 0 |
| CLI hybrid, no advice needed | 5 | 30,863 | 26.2 | 0 |
| CLI OpenAI gpt-5.4-mini | 5 | 15,780 | 9.2 | 0.0097 |
| Glimmer via Bash, repeat | 6 | 36,889 | 43.5 | 0 |
| Glimmer via isolated SSH, repeat | 5 | 19,783 | 19.0 | 0 |

All seven runs passed. These measurements cover a targeted three-module change. Repeat with multiple seeds, a real repository and a forced advisor recovery before drawing broader conclusions.

The browser suite covers a stopped worker, resubmission on that GUID alone, reconnect and Quick Start. Master accepts `/retry` and `/retry 02` for independent work. Failed inventory reads get one automatic retry. Mutating commands require reconciliation. Dependency graphs and handoff approvals are never automatically replayed. The Unix CLI supports `background` and `follow`. Web parallel work uses the request ID and background result channel.

## Coding agent capability review

Existing workflows cover planning, review, skills, project notes, snapshot
recovery, isolated change proposals and parallel SSH execution. Keep the
controller responsible for history and permissions.

Both terminal and SSH coding use the same inference, command feedback,
retry and completion loop. Use `/plan` for a read-only response and
`/build` to start work from the last completed plan in the same project.
Both paths support explicit scoped instructions, named profiles and
read-only Git review. The SSH path adds routing and isolated transport.
Quick Start and launcher-only requests have specialized execution rules.

The local-only `make benchai` benchmark measures a three-module change in
a generated 1,028-file workspace over both Bash and SSH. Future comparisons
should use repeated runs on real repositories with matched models, budgets
and hidden tests, including repository discovery and multi-turn refactors.

The opt-in Mac test `make testai` exercises the same edit and verification
scenario across local Bash and OpenSSH using two providers. It measures
basic task completion. Larger repository changes, sustained parallel
loads and recovery after host failure need separate benchmarks.

Session inspection now includes `/context`, `/cost`, `/tasks`, `/outputs` and
`/output N [OFFSET]`. Shorten old tool results before the summary decision
and retain the stored results for offline inspection.

For local parallel tasks, `/tasks N` shows each worker’s last recorded
outcome and `/parallel resume N` restarts unfinished workers for that saved
task. Successful worker reports are reused. Resuming a coding request
restores its last successful checklist by matching call IDs. A no-op or
standalone Cargo build cannot clear a failed behavior check in the same turn.

| Capability | Implemented | Further validation and work |
| --- | --- | --- |
| Worker handoff | Approved JSON or a single source artifact up to 8 KiB between dependent SSH workers, with central receipts | Resume multi-node dependency graphs with renewed approvals |
| Background tasks | Inspect and restart a selected local worker by task and worker number, cancel via web | Unix background and follow are implemented. Add cross-platform supervision and exit status reporting |
| Questions | Scoped web and desktop choices, live reconnect, durable question and answer events | Restore pending questions across backend restarts |
| Context and budgets | Per-model history thresholds, approximate tokens, saved tool output paging, shared batch request limits and metered usage | Model-specific tokenizers and strict prepayment for estimated charges |
| Workspace recovery | Filtered worker drafts after edit calls, explicit selective recovery, conflict paths and undo | Recovery for commands interrupted before a snapshot |
| Lifecycle hooks | Session-scoped local edit hooks with Bash checks, approvals, timeout and journal events | Additional opt-in events beyond local edits |

## Current priorities

| Priority | Tracking issue | Current scope |
| --- | --- | --- |
| P0 | [Master coordination](https://github.com/leejw51/supercode/issues/1) | Gate dependencies and run a final integration check. Approved JSON handoff is available. File handoff and independent retries are available. Restore dependent work safely after interruption. |
| P1 | [Context and memory](https://github.com/leejw51/supercode/issues/2) | Model-aware budgets, compaction and bounded retrieval |
| P2 | [Background workers](https://github.com/leejw51/supercode/issues/3) | Child tasks, follow-ups and cancellation |
| P3 | [Recovery](https://github.com/leejw51/supercode/issues/4) | Reconcile interrupted work before retry or reassignment |
| P4 | [Inference budgets](https://github.com/leejw51/supercode/issues/5) | Shared usage limits and Advisor accounting |
| P5 | [Automation](https://github.com/leejw51/supercode/issues/6) | Deferred until interactive recovery is reliable |


- Local inference comes first when a compatible Ollama model is detected and no provider was selected. Prefer installed Glimmer. Preserve explicit selections.
- Vibe Shell workers share a single automatic cloud consultation budget per Master request. Only predefined diagnostic labels leave the controller. Keep paid calls disabled in CI and test the four-worker race with a mock advisor.

Vibe Shell is the primary workflow. One Master prompt should coordinate up to 64 authorized terminals, including several GUIDs on the same host. Keep inference, credentials, task history and scheduling on the controller. Each remote project needs only its files, tools and isolation runtime. Use the same coding loop locally and over SSH.

| Phase | Delivery and acceptance | State |
| --- | --- | --- |
| 1. Routing | Profile available tools and project markers concurrently. Accept a plain goal or numbered assignments. Give beginners an explicit single-node choice. Unaddressed nodes stay idle. | Implemented in preview |
| 2. Continuity | Reload per-GUID project facts alongside central history. Treat saved verification as historical evidence. Fresh files and the current instruction take priority. A bare run launches once without extra checks. | Master SQLite stores per-terminal history and verification checkpoints. Broader change summaries pending. |
| 3. Coordination | Track dependencies, ownership and expected outputs in SQLite. Let Master review results, retry unfinished work and hand off only approved artifacts. Show progress, blockers and resume actions per node. | In progress. SQLite records slot numbers, prerequisites and assignments. Workers wait for verified prerequisites and report blockers. A designated integration node waits for all other assigned nodes and must finish with a successful SSH verification command. Approved artifact transfer and retry remain open. |
| 4. Recovery and isolation | Test interruption and reconnect on distinct Linux and macOS hosts. Reconcile in-flight jobs before retry. Add bounded change summaries and allow SFTP only with equivalent project confinement. | Planned |

Regression scenarios include a single goal across hosts, numbered tasks after Quick Start, two GUIDs on one host, stale or malformed context, and cancellation with one worker still running. Keep the eight-worker concurrency limit until load tests justify increasing it.

Run `make -C rust test-ssh-transport` after installing the web dependencies on macOS. The offline test uses OpenSSH multiplexing and a private SSH server over pipes. Four projects share one temporary home. The test checks centralized per-project checkpoints, Unicode output, exit codes, a disconnect during a write and a new connection. It skips interactive login and uses no model. The optional local Ollama tests `quick_start_live` and `autonomous_project_live` can use the same transport with `VIBE_TEST_SSH=1`. Set `VIBE_TEST_FOLLOWUP=1` for the extended test with Quick Start, a four-node run, two numbered replacement tasks and a two-node run. Check that nodes 03 and 04 remain unchanged. Physical hosts and network faults require separate verification.

1. Keep local execution safe. Test OS isolation and command approvals, then exercise interrupted and nested jobs under the same restrictions.
2. Make long tasks reliable. Persist dependencies, deadlines and evidence. Replay interruptions at each boundary and resume only unfinished work.
3. Expand interactive debugging and collaboration. Reconnect to running services, cancel individual workers and review changes before merging.
4. Prefer existing Bash commands and project-local Playwright. Keep basic MCP support. Defer a separate plugin system. Prioritize autonomous verification and recovery.

### Autonomous execution and transfers

- Implemented for coding tasks. Master assigns outcomes. Workers choose Bash actions using current tools, project conventions, history and fresh command results. The controller enforces project boundaries and cancellation. A worker sees its own bounded root guidance. Master receives inventory labels. A bare run remains a single launch.
- Dedicated SFTP support is deferred. Use the existing SSH Bash channel for project work. For any future transfer feature, let the agent request an artifact by relative path and authorized source and destination node IDs. The controller owns authentication and must verify confinement at both endpoints, including link and rename races. Disable transfers on hosts without an enforceable boundary. Never pass credentials or arbitrary SSH destinations to the model.
- Before enabling transfers, test size limits, private staging, checksum verification, atomic publication without overwriting existing files, interruption cleanup and an audit record without file contents. Reject traversal, links, unauthorized nodes and changed destinations. Stop on ambiguous transfer state and reconcile before retry.

## VIBE SHELL — implementation in progress

The first implementation extends manual SSH. The planner and workers follow the active provider and model. Numbered assignments bypass planning. A grouped command such as `01,02: run` reuses each node’s verified executable when it is still present. The server coordinates workers over independent OpenSSH channels, without installing a model or daemon remotely. A single account-scoped SQLite queue tracks state by batch and terminal GUID. Up to 64 sessions share a grid with eight concurrent worker slots. Scheduled jobs remain deferred under C5.

- Implemented in the preview: scaled terminal surfaces, inline SSH input, a natural-language Master node, adaptive Fit and vertical stacking, GUID copy, confirmed bulk close, standard-session duplication, pan and zoom, directional pulses, per-worker command replay, project checks, independent test and repair loops, worker and batch cancellation. Manual login and the AI channel have independent input streams.
- Quick Start runs each Rust demo with Make and checks the interactive folder against the GUID-specific project. The grid retains Master and terminal text in the account database until CLEAR. Verify every sudo approval against its originating session.
- Pending: validate on physical hosts across operating systems, coordinate dependent tasks across hosts, richer editor and debugger events, durable receipt correlation, usage totals and explicit reconciliation of interrupted tasks. The preview replays model commands locally and never injects animation frames into a shell.
- Custom assignments share the Vibe Coding agent loop and completion review. SSH supplies the sandboxed Bash transport. Agent history is scoped to each account and node GUID, persists across turns and resets with CLEAR.
- Test grids reuse independent GUIDs for 2×2 and 3×3 layouts. SQLite stores the active grid, viewport, terminal selection and reported directories. Remote workers run inside `~/.supercode/user/<account>/vibeshell/<guid>/`.
- Quick Start distributes four Rust exercises (MPSC, quicksort, sliding window and binary tree insertion and inversion) in parallel and verifies each with an independent test. Per-node cursor trails show command replay. The browser suite uses disposable SSH and a deterministic model fixture. The opt-in local Ollama Quick Start test compiles and runs the generated Rust in isolated local folders.

**Goal.** Vibe Shell coordinates work across SSH terminals on selected machines from a single prompt. A Three.js view shows each terminal typing, editing, building and testing in real time. The user can follow several cursors at once and focus any tile to inspect the actual session.

### Core experience — watch the work unfold

The dashboard combines current-folder usage, the selected task and a summary of the latest Vibe Shell batch. Keep terminal content out of the dashboard status response. Show proportions only when both classified token counts are complete. Link back to the SSH grid, where numbered controls frame individual workers without taking keyboard control.

Keep GPU rendering optional. Use the local artwork when WebGL is unavailable, stop drawing idle scenes and honor reduced motion. Check compact screens, keyboard navigation, both themes and long translated labels before release.

One prompt starts a live coding and debugging session. Each worker takes a step, reads the actual result and chooses its next action. Keep the session open across edits, tests and fixes. Avoid bundling an entire task into a single opaque shell script.

- Show the active file and line alongside the terminal. Follow the cursor to the relevant code, highlight a selection, show edits in readable chunks and mark the save when the remote write succeeds.
- During debugging, show the failing assertion or error, follow the worker to the relevant source line, show the correction and rerun the same check. Show breakpoints, stepping and variable inspection only when the debugger reports them.
- Let each machine progress at its own pace. Keep real pauses visible during builds and tests. Use natural typing cadence for edits and show pasted blocks as blocks. Keep cancellation immediate and offer a jump to live output.
- Derive the display from actual actions, file changes and tool results. For an atomic patch, animate the confirmed diff as a replay. Never invent keystrokes, failures or debugger events to fill time.

**Acceptance scenario.** Start two workers from one prompt. While one compiles, follow the other opening a file, reproducing a failing test, locating the fault, editing, saving and rerunning the test. A viewer must be able to identify what failed, what changed and which check passed from the live view alone. Compare the resulting files and exit statuses with the displayed events.

### Live message flow

Give each terminal a unique, persistent GUID (UUID v4) at creation. Keep it across reconnects, renames, grid rearrangements and focus changes. Two terminals on the same machine have different GUIDs. Never reuse a closed terminal's GUID. Display a short unambiguous label on each tile and the full GUID in its details. Validate ownership separately from identity.

- Draw a wire between the master node and each connected terminal. Animate a directional pulse for every actual outbound command, acknowledgment, progress update, result, error and cancellation. Concurrent messages in opposite directions must remain distinguishable.
- Show terminal-to-terminal exchanges along their actual route. When the master relays a message, animate both hops in order. Show a direct wire only for a real direct exchange. Highlight the selected terminal's incoming and outgoing traffic and dim unrelated wires.
- Record message ID, correlation ID, source and destination identifiers, sequence, event type and delivery state. Show sending, receipt, failure and timeout distinctly. A pulse reaching a node cannot establish success. Use receipt events and command exit status. Exclude payloads, credentials and raw terminal text from wire labels.
- Keep traffic legible with 64 terminals. Group bursts visually with counts, preserve individual events in the timeline and provide static directional indicators for reduced motion.

**Acceptance scenario.** Open two terminals on the same host. Send a task from the master to A, relay A's result to B, then return B's verification to the master. Verify directions and event order against the message log. Reconnect A and rearrange the grid during delivery. Confirm that each pulse still targets the right GUID, a duplicate receipt is counted once and a dropped message never appears delivered.

| Stage | Deliverable | Acceptance check |
| --- | --- | --- |
| V1 | Persistent terminal GUIDs, master node, bidirectional message wires and Rust and Leptos session selection with a Three.js grid from 1×1 to 8×8. Show live state, host aliases, focus, connection loss and independent cursors. | Exercise 1, 4, 16 and 64 synthetic sessions. Reject a 65th session. Resizing and switching focus preserve identity. |
| V2 | Animate actual input and edits as human-paced typing. Keep separate ordered event queues for each terminal. Support Korean text, backspace, multiline edits, catch-up and reduced motion. | Replay concurrent fixtures. Cursor position, text and completion match the real terminal. Animation never sends keystrokes or delays cancellation. Never render secret input. |
| V3 | Bind each selected SSH session to an approved remote project directory and a restricted execution environment. Keep credentials in the existing SSH authentication flow, outside prompts and logs. | Use disposable SSH fixtures. Reject unapproved hosts, stale sessions, path escapes, destructive commands and commands during password prompts. |
| V4 | Give the agent one goal and a bounded set of remote Bash workers. Inspect each project, coordinate dependent edits, run tests, repair failures and report per-host results. | Run one prompt on two isolated fixtures with different tasks. Break one test, repair and verify it, and preserve the other host's changes. |
| V5 | Per-session and global cancellation, manual takeover, SQLite checkpoints, reconnect, usage accounting and final report. | Disconnect during a write. Reconcile the result before resuming, prevent duplicate commands, and show verified, failed and interrupted hosts separately. |

Use synthetic data for development and CI. Do not auto-connect saved hosts. Keep the grid size independent of concurrency limits and provider budgets. Render actual terminal events in live mode and label any fixture replay as a demo.

## Operating rules

- Work only in the explicitly selected project. Run autonomous tools under OS isolation, with private scratch space and read-only runtime dependencies. Refuse unsupported configurations. Preserve the user's existing edits.
- Persist goals, tool intent, results, review decisions and usage. Reconcile uncertain writes before retrying. Replan on failed checks and repeated attempts. Stop on user cancellation, a real blocker or a limit. Resume explicitly after restart.
- Keep model choice, credentials, workspace locations, transcripts, recordings, personal data, wallet data, generated artifacts and raw logs out of Git. Use synthetic fixtures, anonymous commit metadata and local checks before publication.
- Run deterministic tests first. Exercise installed local Ollama models in disposable projects. Never use paid credentials in CI. Defer the single authorized live cloud test until the full implementation and offline checks pass.
- Commit independently tested increments locally. Review file diffs and commit metadata before any public push.

## Phase 1 — Runtime and recovery

| ID | Implemented | Next acceptance gate |
| --- | --- | --- |
| A1 | Pinned goals, evidence review, failed-check replanning, mid-turn web updates and stale action rejection | Track todo dependencies and detect repeated ineffective changes across models |
| A2 | SQLite goals, tool IDs, interrupted-call protection, Ctrl+C/Z and resume | Inject crashes around each write, recover nested work and reconcile uncertain results |
| A3 | OpenAI stream parsing, bounded Bash preview and activity | Exercise partial streams and reconnect cursors on every provider |
| A4 | Compaction, overflow recovery and complete local history | Apply model-specific context limits, background summaries and child accounting |
| A5 | Project sandbox, destructive command checks, Bash disable switch, optional network denial and one-time web or desktop approval | Add policy revocation, CLI approval and platform tests. Linux isolation needs validation. Windows agent execution remains blocked without isolation |
| A6 | Local and cloud usage cards, task limits, persistent advisor switch, one consultation per goal and protected test environments | Reconcile concurrent spending, deadlines and unknown prices. Verify one live paid request only after offline gates pass |
| A7 | Scoped instructions, project skills, command and agent profiles | Initialization workflow, profile permissions and reload during long sessions |

## Phase 2 — Coding, collaboration and debugging

| ID | Implemented | Next acceptance gate |
| --- | --- | --- |
| B1 | Bash tools plus versioned batch replacements, preflight and conflict-aware rollback | Crash recovery during batches, large logs and formatter failures |
| B2 | Private Git snapshots, diff, selective undo/redo, paths with spaces and preservation of unrelated edits | Exercise dirty worktrees and staged changes across platforms, add alternate VCS support |
| B3 | Parallel reviewers, two isolated writers, individual cancellation, transactional proposal records and restart of unfinished workers | Crash injection between Git object retention, journal commit and parent response delivery |
| B4 | Project search, SQLite memory, owner-scoped sessions, fork by turn and reversible archive | Private transfer and redacted export/import including attachments |
| B5 | Service readiness, SSH tabs and per-session PTY with input, resize, replay, interrupt and cleanup | Verify platform support, service port release and completion notifications |
| B6 | Loopback Playwright probes, frames, dialogs, accessible names, forms, timing traces and error checks | Add multi-tab workflows, CPU and heap profiles and accessibility audits |

## Phase 3 — Integrations

| ID | Available now | Next acceptance gate |
| --- | --- | --- |
| C1 | Explicit MCP stdio calls | Maintain local list and call behavior with timeout and isolation tests |
| C2 | Local skills and Bash tools | Use project commands and scripts. Separate plugin management is deferred |
| C3 | Five provider families and Ollama presets | Capability catalog, custom endpoints, account switching and quota handling |
| C4 | Image input, generation and saved artifacts | Track provenance, retention, media jobs, previews and consent for transfers |
| C5 | SSH and user-initiated remote commands | Deferred to the automation TODOs below |

### TODO — Deferred automation

- [ ] Scheduled tasks. Run a user-defined command at a chosen time or interval in an approved project. Support pause, cancellation and duplicate prevention after restart.
- [ ] Remote automation. Dispatch jobs to explicitly paired machines within approved folders. Track results, handle disconnects and revoke access.

## Phase 4 — Product surfaces and distribution

| ID | Available now | Next acceptance gate |
| --- | --- | --- |
| D1 | CLI, web and desktop sessions, progress and usage | Command palette, file navigation, annotations and keyboard accessibility |
| D2 | Remote API and command execution | Versioned SDK, subscriptions and reconnect contract tests |
| D3 | Local settings, audit logs, packaging and CI | Redacted diagnostics, upgrades, rollback and clean uninstall tests |

## Verification record

- `make test` passed 72 Rust and three Python tests plus local integration checks. Two live-model tests are excluded by default. Regression coverage includes `declined_web_command_never_reaches_bash`, `web_approval_is_scoped_and_single_use`, `incomplete_build_keeps_working_until_verified`, `steering_survives_restart_and_invalidates_stale_calls`, `interrupted_advisor_is_never_charged_twice` and `split_counts_each_delta_once_and_keeps_unclassified_history`.
- `make test-browser` passed dashboard refresh with synthetic counts, Korean input, SSH, private fork and a failing browser interaction followed by a successful replay.
- `make test-ollama` repaired a faulty function and passed 121 independent checks with Glimmer, Inkling and Qwen. Glimmer is the default test model.
- `make test-ollama-phonebook` passed with Glimmer and Inkling. Independent processes built the generated Rust project and exercised persisted phonebook entries. No paid cloud tests ran.
- Phase 2 checks include `batch_preflights_and_rolls_back_on_late_conflict`, `private_checkpoint_undo_redo_and_conflict`, `cancel_one_writer_preserves_sibling_proposal` and `terminal_round_trip_and_replay`. Integration tests cover session archive and restore, PTY isolation and transcript exclusion. Browser fixtures exercise iframe forms, expected and unexpected dialogs, timing traces and worker controls.
- `make test-ci` runs three offline CLI checks in GitHub Actions. It verifies paid test guards, protected paths and versioned batch edits with zero recorded provider requests.
- Repeat tests after implementation changes. Check public content and commit metadata before publishing. Never include local paths, credentials or raw logs in reports.
