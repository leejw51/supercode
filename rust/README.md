# SUPERCODE

Supercode is an on-device autonomous coding agent. It uses Bash for editing, building and debugging. Rust coordinates tool execution, verification, cancellation and recovery.

Use an installed Ollama model and disable Advisor for local-only inference. Model commands run under a project file policy on supported systems. Network access is enabled by default. Explicit shell commands and SSH use your account permissions. Keep credentials outside the project.

**Network access** depends on the owner in `~/.supercode/.env`. With an owner,
the default listener is **0.0.0.0:8743**. Without one, only loopback is allowed.
Use `supercode --bind 127.0.0.1:8743` to stay local after owner setup.
Keep this service on a trusted private network. Both web and native clients can run unrestricted Bash.

## Desktop app

For the login-free Tauri app, see the [macOS build instructions](../README.md#macos-desktop). The network and wallet instructions below apply to the standalone server.

## Run

Use a recent stable Rust toolchain, Bash, Make, C build tools, Cap’n Proto and Trunk (`brew install capnp trunk` on macOS). Install the WASM target with `rustup target add wasm32-unknown-unknown`. From this directory:

```bash
make install
# Server with an editable prompt
supercode
# Optional second terminal
supercode client
# Or work without a server
supercode run "Inspect this project and run its tests"
supercode run --resume
```

Run `make install` to copy the release executable to `~/bin/supercode`.
Launch it from the project you want to edit. The foreground server opens
an editable prompt on a terminal. It shares the session with native and web
clients. Use `--headless` to disable input. Redirected stdin also leaves
the server headless. Answers go to stdout. The editor uses stderr and
defers background diagnostics while you type. `client` and `run` also
open the editor when no prompt is supplied. Use `/quit` or Ctrl+D to exit.

## Providers

Choose **Setup** in the authenticated web console or use a command such as
`supercode run --provider claude "Check the tests"`. With no provider selected, startup probes the loopback Ollama server for up to two seconds. Supercode prefers installed local Glimmer, Inkling, then Qwen3 presets, followed by another eligible local model. An explicit model override must match an installed model. If detection fails, OpenAI remains the default. Use `--local` to require Ollama. Use `supercode --provider gemini` to start a Gemini server.
Changing provider in Setup restores its last active session for this project
or creates a new one. Wait for running tasks to finish before changing provider.

| Provider | API key | Model override |
| --- | --- | --- |
| openai | OPENAI_API_KEY | OPENAI_MODEL |
| claude | ANTHROPIC_API_KEY | ANTHROPIC_MODEL |
| grok | XAI_API_KEY | XAI_MODEL |
| gemini | GEMINI_API_KEY | GEMINI_MODEL |
| ollama | No key | OLLAMA_MODEL |

Provider selection uses `--provider` or `--local`, then saved Setup, then
`SUPERCODE_PROVIDER` in the global .env. For keys the order is saved Setup, exported
variables, project .env, global .env. Use **Save key only** to replace a
provider's key without switching provider or model, even during a task.
Running turns finish with their original key. Leave the field blank when
changing only the model. For model IDs, Setup takes priority over
the shell and global .env. Choose **Load models** after entering a key to
query the provider before saving, or enter an ID manually. Click the model
in the console to change it for subsequent turns. Web setup stores keys and
preferences in a private plaintext `~/.supercode/settings.jsonl` file.
The API returns configuration status only. The next model call uses the
new settings. Listing models does not guarantee tool or vision support.
OpenAI and most Ollama models use Responses. Qwen3 uses native structured Ollama actions. Claude, Grok and Gemini use their
Chat Completions compatibility endpoints. Choose models supporting tools
and, for image work, vision.

## Terminal and images

Run `supercode --help` or `supercode client --help` for the Clap options.
The client checks the server with `GET /v1/status` before opening the UI.
Use `--url` or `SUPERCODE_URL` to override the local client address.

```bash
supercode client --image screen.png "Review this layout"
supercode run --paste "Explain this error"
supercode client -i before.jpg -i after.webp "Compare these screenshots"
```

Copy an image and press Ctrl+V in the terminal, or enter `/paste`.
Use `/image PATH` to attach a file. Numbered badges show pending images.
Backspace with an empty prompt removes the last image. `/clear` removes all.
Ctrl+J inserts a newline, ↑ and ↓ browse history, and `/help` lists shortcuts.
In the web console, paste into the composer or choose **＋ Image**.
Click a thumbnail to remove it.

The client reads attachments locally and sends the image bytes to the server
with your prompt. Up to four PNG, JPEG or WebP files totaling 8 MiB are
accepted. The client sends images to the selected model. SQLite and JSONL
store references to private GUID files in the provider's files directory. Use a vision-capable model. The default local Qwen3
model is text-only. Avoid sending screenshots containing secrets.

In **Vibe Coding**, **Capture server** takes a screenshot of the server
desktop. Review it before sending a question. Cancel discards the preview.
On macOS grant Screen Recording to the launching application. Linux requires
a graphical session with grim (Wayland) or gnome-screenshot. Capturing a
headless host without a display is unsupported.

For visual debugging, the existing Bash tool sets `SUPERCODE_SCREENSHOT`
to a private temporary PNG path for each model command. For example, in
a Playwright script called by Bash use
`await page.screenshot({path: process.env.SUPERCODE_SCREENSHOT})`.
The next inference receives the image, and the temporary file is discarded.
The agent can send these images automatically. Use only trusted workspaces.

## Interactive commands

```text
> ls -la
> pwd
> git status --short
> !rg 'TODO' src | head
> Explain the TODOs and fix the first one
```

`ls`, `pwd`, and `git status` with simple flags run directly in Bash.
Prefix any other command with `!` to run it directly. These commands need
no model connection. Their output is saved in history and sent as context
on the next model turn, so avoid printing secrets. Ordinary requests go
to the coding agent, which can run Bash repeatedly to inspect, edit and test.

Each command uses a fresh `bash -c` in the session base folder with stdin closed.
Use `cd subdir && ...` within one command. The model receives the exit status
and a 32 KiB preview of combined output. Commands print to stderr, answers to
stdout. Direct commands have no timeout. Model commands have a time limit. During an interactive task on macOS or Linux,
Ctrl+C and Ctrl+Z cancel the foreground task and its Bash process group.
At an idle prompt either shortcut exits. The desktop and browser chat also
have a Cancel button. SSH tabs keep their own terminal shortcuts. Closing a
browser tab can leave accepted work running. Cancelling does not undo edits.
Completed steps and their command output remain in session history.

### Coding workflows

These text commands read the current coding session locally. They do not
request an AI response, rerun commands or add their output to model history.

- `/context` estimates history size in serialized bytes after shortening
  older tool results. The last six records keep their full output. The
  checkpoint text is counted separately. The displayed token estimate uses
  four bytes per token. Actual provider counts can differ substantially.
  Set `SUPERCODE_CONTEXT_BYTES` for the default history threshold (96000)
  and `SUPERCODE_MODEL_CONTEXT_BYTES` for exact model overrides, for example
  `'{"muse-glimmer-1.5:30b":65536}'`. Each threshold must be at least 8192
  bytes. Current goals and complete tool exchanges can exceed a threshold.
- `/cost` breaks down recorded calls, tokens and estimated cost for this
  session and folder. The latest task is already included in the totals.
- `/tasks` shows the last recorded event and command count for up to 20
  recent goals. Use `/tasks N` for a saved goal and its worker outcomes,
  or `/progress` for the latest goal. Use `/tasks N 2` to see the last
  40 recorded lifecycle and command status events for worker 2.
- `/outputs` lists the 20 latest saved tool results. Use `/output 3` to
  read result 3, then `/output 3 4096` for the next page. The offset counts
  Unicode characters. Only text retained in the session is available.

- `/status` and `/diff` show the current directory’s Git state, tracked
  changes and untracked names. Direct commands need no model.
- `/plan TASK` sends Git status and up to 400 paths. `/review` sends the
  tracked diff and untracked names. Snapshots use the Bash output limit.
  Both modes disable model tools. On a non-Git project, planning uses a
  bounded top-level inventory. A review needs a Git repository.
- Use `/build` immediately after a successful `/plan TASK` to implement
  and verify that task in the same session and folder. `/build TASK`
  starts a new explicit implementation request. Use the same commands
  in Vibe Shell, for example `01: /plan Add CSV export` then `01: /build`.
  An analysis response does not replace the last verified launcher.
- For `run` or `실행해줘`, Supercode checks the current session for the most
  recent program and matches it against the workspace. A standalone Rust
  example can run beside an unrelated Makefile. Its executable stays next
  to its source. Specify `make run` to request the Makefile explicitly.
  Explicit `/skill`, `/command`, `/agent` and `/scope` selections read
  guidance from the selected project on the executing machine. SSH
  rejects directory links, linked profiles and oversized probes.
- `/compact` asks the model to summarize its working context. Subsequent
  requests use the completed summary while SQLite and JSONL retain history.
- Each model turn reads project guidance only from the selected working
  directory. The first nonempty regular file wins
  in the order `AGENTS.override.md`, `AGENTS.md`, `CLAUDE.md`. The limit is 32 KiB.
- On macOS, model Bash calls and project snapshots use a file access policy
  with the working folder, private temporary storage and runtime paths
  (including Homebrew, Xcode and Rust). Each agent turn has a fresh temporary home shared by its Bash calls.
  Helpers that require private settings, image API credentials or history
  cannot use your normal home directory. Supercode still saves the session and
  supplies project notes. Network access and file metadata are not isolated.
  Linux autonomous commands require Bubblewrap at `/usr/bin/bwrap`.
  Windows currently refuses autonomous Bash until a project sandbox is available.
  Explicit direct shell commands such as `!cat` run with host privileges.
  Use a separate session when switching projects.
- Model inspection commands time out after ten seconds. The agent receives
  the timeout as a tool result and can continue. Builds and tests should use
  the edit and verification phases as appropriate.

## Run without a key

With Ollama running and a local tool-capable model installed:

```bash
ollama pull qwen3:1.7b
supercode run --local "Run the tests and explain any failures"
supercode run --local --resume
```

The local client skips .env and OpenAI entirely and connects to
`127.0.0.1:11434/v1/responses`. Set OLLAMA_MODEL to choose another installed
model. Use a local model for offline inference. Local sessions live in
`~/.supercode/local/` to keep them separate from OpenAI sessions. Bash
still has filesystem and network access in both modes.

### Ollama presets and optional cloud advisor

Choose **Setup → Ollama** and pick an installed preset. **Load models**
queries the local server. Selecting a preset does not download it.
Both local test targets default to `muse-glimmer-1.5:30b`. Set `OLLAMA_MODEL`
to override the test model without changing the server’s saved model.
The phonebook test starts in an empty disposable folder and checks the
result through independent Cargo processes.

```sh
make test-ollama
make test-ollama-phonebook
OLLAMA_MODEL=inkling-2-mini:26b-a5b-nvfp4 make test-ollama
```

**Advisor is on by default.** In **Setup → Ollama**, select a cloud provider and model or uncheck the advisor switch and apply. Setup stores these preferences in `~/.supercode/settings.jsonl`. A previous explicit Off remains off. Use `SUPERCODE_ADVISOR=off` to disable consultations for a process.

Automatic advice requires a provider key saved through **Save key only**. Two failed checks or repeated premature completion attempts can trigger one paid consultation. Automatic requests include only fixed technology and failure labels. Vibe Shell uses one automatic consultation at most across all workers for each Master request. Master and worker opt-outs apply. Direct `/advisor TASK` is restricted to local coding and sends your task text. Omit secrets. The advisor gets no files, history, tools or images. The agent records the attempt before sending it, limits output to 1,536 tokens and never retries that consultation for the same goal. Ollama continues locally if automatic advice is unavailable.

The Dashboard refreshes every two seconds while visible. **Local AI** and **Cloud AI** count API calls and reported input, output and total tokens across the current owner's sessions in this folder. Advisor calls count as cloud. Older unclassified calls appear separately. Prices in USD, KRW and HKD are estimates. Ollama calls assume a locally hosted model. Avoid cloud-backed models for offline work.

## Server, web console and remote client

Use OpenSSL 3 for the one-time certificate setup. Start the server in the
project you want to control. It stays in the foreground until you exit the idle prompt.

```bash
# Bare supercode starts this server too. First loopback launch creates TLS files.
supercode server                  # add --local for Ollama, --resume to continue
```

Without an owner the default is `127.0.0.1:8743`. Remote bind overrides
are rejected. Once the owner is registered, restart for the default
`0.0.0.0:8743` listener. Use `--bind` or `SUPERCODE_BIND` to override it. Anyone who
can authenticate can run unrestricted commands as the server account.
Run one server per project. Sessions can point at the same directory, so concurrent
tasks can edit the same files. Avoid overlapping writes across sessions.

### Wallet workspace

Once an owner is configured, use **＋** above the composer for a new session
and **•••** to edit its name and base folder. Click the current path to browse
server directories. Saving a new path creates missing directories, as does an explicit session directory change. Browsing leaves the filesystem unchanged. New sessions default to the selected folder. Each session
keeps its own working directory across restarts under the same launch project.
Use `/rename NAME`, `/cd PATH` or standalone `cd PATH` and check with `pwd`.
Wait for an active task to finish before moving its working directory.
A folder change preserves conversation history and imposes no sandbox. The server prompt
and HTTP/3 clients support `/sessions`, `/new NAME` and `/switch ID`. These
commands use the server's current session. Each browser pins its requests
to its selected session. Already accepted web tasks continue after the
browser disconnects. New logins and restarts resume the last selected
session for the active project and provider. A server restart stops running
commands. It never automatically replays them.

Use **Master** or `/master` for the management session for this project
and provider. Open any session from its list, edit its name and folder,
or type a task in the composer and press **Send** on the target row.
Work runs in that session. Its transcript retains the result. Concurrent
sessions can modify the same files, so choose separate working trees
for independent edits.

SUPERCODE creates `~/.supercode/user/<lowercase-wallet-address>/` using
the authenticated owner. In Vibe Coding, **＋** opens a new session.
Use **Sessions → Archive** to hide a tab and **Sessions → Archived → Restore**
to reopen it with its history and workspace. Archiving the last open tab
creates a blank session. Master, running tasks and active terminals are protected.
**Clear** erases the current history. Archiving keeps it.

The header tracks cumulative local and cloud tokens for this session, or the
latest batch in Vibe Shell. Select the meter for input, output and call counts.
An estimated USD total appears only when every reported cloud call has a known
price. It uses standard token rates including cached input and excludes extra
charges such as tools. See the [OpenAI price table](https://developers.openai.com/api/docs/pricing).

The owner's `sessions.sqlite` stores session IDs, titles, folders, selection order
and archive status per provider and project. On first use, Supercode imports
`sessions.jsonl` once and keeps the original file as a backup.
Provider-prefixed JSONL files mirror session events. The existing SQLite
databases remain authoritative for replay, records and search. Back up the
entire `~/.supercode` directory privately. The wallet directory organizes
state on this server. The deployment still has one owner with unrestricted
host access.

### Tailscale HTTPS for iPad and other browsers

After setting up the owner, connect this host to Tailscale with MagicDNS and
HTTPS certificates enabled. Run `make install`, then `make cert` once and
restart `supercode`. Open the printed **Tailscale HTTPS** URL on a device
connected to the same tailnet with access to TCP 9443. Use the DNS name
with port 9443. When MagicDNS resolves the Tailscale IPv4 address,
startup also prints its IP URL for diagnostics. Direct IP access can fail
during TLS negotiation. Use the DNS URL for login. Tailscale Serve manages the browser certificate. No
device CA installation is needed.

The private Serve route proxies HTTPS to the self-signed loopback upstream
at 127.0.0.1:8743. It does not enable Funnel. While
`~/.supercode/tailscale.jsonl` exists, the server uses this local bind
instead of the normal bind options and accepts the saved web origin for
owner login. Without an owner, setup remains local. Run `make cert` again
after a machine rename. To undo this setup, confirm the 9443 mapping with
`tailscale serve status`, run `tailscale serve --https=9443 off`, then move
the JSONL file aside and restart. The default owner bind exposes the server
on all IPv4 interfaces, so use `--bind 127.0.0.1:8743` for local use.

### Web console

Open `https://127.0.0.1:8743` after verifying and trusting the server
certificate. After owner registration and restart, choose a printed LAN
URL from another device. The managed localhost certificate setup uses
OpenSSL 3 and its CA key to issue a 30-day in-memory certificate covering
local addresses. Custom certificates or an offline CA require a certificate
with the right subject alternative names. To provision one before first
launch, use e.g. `supercode init IP:192.168.1.10`.

For DNS use `init DNS:host.example` and set
`SUPERCODE_ORIGIN=https://host.example:8743` to the exact browser origin.
The certificate script refuses to overwrite an existing TLS directory.
Transfer the public CA certificate only over a trusted channel. Protect
the CA key offline. Do not bypass browser certificate warnings.

1. On first setup, use the single-use code printed in the server terminal.
   With stderr redirected the server reports a private temporary file
   containing the code. The file is removed after enrollment. Generate
   a dedicated signing wallet in the browser and back up the words privately.
   Never enter a funded wallet phrase. The browser runs code supplied by
   your server, so only use a server and device you control.
2. The browser derives account zero at `m/44'/60'/0'/0/0` and an ML-DSA-65
   key using FruitNationMessenger2's root and login derivation labels.
   It signs an origin-bound 120-second challenge locally with both keys.
   The Supercode signature context is separate. The application sends the
   proofs, public key and setup code. It does not send the phrase.
3. The first verified owner is recorded in `~/.supercode/.env` as
   `OWNER_WALLET` and `OWNER_PQ_KEY` (a SHA3-256 public-key fingerprint).
   A preconfigured address must match. Later logins require both signatures.
   Sessions expire after an hour, on logout or when the server stops.
4. The browser uses HTTPS with JSON and streaming NDJSON. Browser TLS negotiation
   depends on the device. The login signatures are hybrid, while the session
   uses an ordinary secure cookie. This implementation has not been audited.

The header shows the navigation protocol and updates when a live feed from
the direct HTTPS server opens. The server advertises HTTP/3 via Alt-Svc on
a separate UDP port so the native HTTP/3 endpoint still requires a client
certificate. The browser uses its existing session cookie and origin checks.
Set `SUPERCODE_WEB_H3_PORT` to a free UDP port to use a fixed firewall rule.
By default, the OS picks the port and the server prints it at startup.
Use the normal HTTPS URL. A browser may stay on HTTP/2 or HTTP/1.1 depending
on certificate trust, network access and protocol negotiation. Tailscale
and other TLS proxies negotiate their own transport. Desktop uses a private
loopback connection. To install the PWA on iPhone open the trusted HTTPS origin
in Safari, choose Share, then Add to Home Screen. A live server is required.
The service worker provides a reconnect page and does not cache private data.

Notes accept hashtags separated by spaces or commas. Filter notes by title, body or tag.

### Web preferences and SSH

The header controls language, light or dark theme and horizontal or vertical
layout. Vertical places the navigation above the workspace and horizontal puts it on the left. The browser uses localStorage first and syncs preferences to
the signed-in owner’s settings. IndexedDB stores unsent text and images by
wallet, project, provider and session on this device. Sending clears that draft. Signing out
clears the browser’s draft store. Use a private browser profile on trusted
devices. System reduced-motion preferences disable animated effects.

Use **Setup → Web font** to choose a family and preview the size. In
**SSH**, **Aa** controls the monospace font independently. Both follow the
theme. The terminal streams UTF-8 and uses xterm's Unicode grapheme addon.
Compose text directly in the terminal or use **IME** and select **Insert** (text only) or **Enter** (text plus Return). **Exit full screen** returns to the workspace.
Set a UTF-8 locale on the remote machine for correct character handling.

**SSH** supports multiple live connections. Select **＋ Connection**,
enter the destination and optionally select **Save to favorites**. Each tab
uses its own WebSocket and PTY. Favorites and tab destinations sync through
`ssh-favorites.jsonl` and `ssh-tabs.jsonl` in the wallet directory. Rename a tab
with **•••**. Refreshing, losing the network, signing out or switching
devices detaches the browser. On login, live tabs reattach to the running
server PTYs with the last 4 MiB of output per connection held in RAM.
Multiple browsers share input and output. The terminal replays recent bytes,
so full-screen applications may need a redraw. The backend continues to
run disconnected shells, including administrator shells. **Disconnect**
or close the tab to end one. A server restart or a lost upstream SSH
connection ends the shell. Reconnect manually in that case.

The server sends SSH keepalives after 30 seconds of inactivity and checks the
browser connection every 25 seconds. The last SSH view is saved in `view.jsonl`.
Shell integrations reporting OSC 7 or OSC 1337 CurrentDir update the saved
folder. Otherwise click **pwd** at a shell prompt or edit the path manually.
Click **cd** at a shell prompt to return to that directory after reconnecting.

OpenSSH runs on the server using its keys, SSH agent or interactive login.
Verify new host fingerprints independently. SSH config aliases, agent
forwarding and X11 forwarding are disabled. The OpenSSH askpass helper
sends prompts separately from terminal output. Use **Save to encrypted wallet vault**
to save a login or separate administrator password. Older browser passwords
can be migrated on approval. Each use requires approval. **Admin** opens
a separate sudo login shell. In a regular terminal, typing `sudo su`, `sudo su -`, `sudo -i` or `sudo -s`
can also offer approval for 30 seconds on a matching password prompt.
Terminal output can be imitated by remote programs. Approve only when you
expect the prompt and trust the host. Enter passphrases and OTPs manually.

The browser derives a separate vault key from the mnemonic. Each entry uses
a random AES-GCM key wrapped with AES-KW. The server stores encrypted records
in `vault.jsonl`. Sign in with the same words on another device to recover them.
There is no reset for lost words. The browser caches encrypted copies in
localStorage using a non-exportable IndexedDB key and keeps a wrapped vault
key in sessionStorage. Sign out to clear these caches. **Forget password**
and **Forget sudo** remove the corresponding synced record. Rotate a password
at the remote host to revoke it.

Trust the browser, the SUPERCODE server and the destination. On approval the
password passes through the live server to OpenSSH. Encryption at rest cannot
protect against compromised scripts or hosts. Use a verified HTTPS origin.
SSH scrollback grows in memory during the connection. Full screen expands
the current terminal. AI Assist sends the question and reviewed excerpt to
the selected model only on submission. Check for secrets first. It has no
command tools and does not append to the coding transcript.

### Native HTTP/3

```bash
supercode client ls
supercode client --url https://127.0.0.1:8743
```

The CLI uses UDP on the same port. TLS 1.3 requires X25519MLKEM768 key
exchange and client certificates. Native authentication is independent of
the web owner login. Possession of a trusted client key grants Bash access.
Provision only `ca.pem`, `client.pem` and `client.key` on the client under
`~/.supercode/tls` or `SUPERCODE_TLS`. Keep the server key on the server.
The certificate signatures are classical. The server and client use
packed Cap’n Proto (`event.capnp`) for `POST /v1/turn`, media type
`application/x-capnp-packed`. A `Turn` contains a prompt up to 32 KiB and an optional list of image bytes.
A `Reply` returns output, success and working directory. No TCP fallback
is used for native remote calls. Check history before retrying interrupted
commands as the server might already have run them.

## Album and logs

**Album** is wallet-wide across providers. Files stream to the host, up to
8 GiB per upload. Images, video, PDF, other binary files and large books
use GUID filenames under `~/.supercode/user/<wallet>/files/`. The adjacent
`album.db` holds names, MIME types, sizes, hashtags, a contentless FTS5
index of UTF-8 text and small text bodies (up to 1 MiB). Search by filename,
tags or indexed words. Byte ranges support video seeking. Playback depends
on browser codecs. PDF and scanned pages have no OCR. Both album and history
databases use transactional schema migrations with SQLite user_version.
Back up the entire directory before upgrading. File extraction during
migration can require extra space. Stop older servers before upgrading.

**Logs** displays the latest operational events from the private
`~/.supercode/logs/events.jsonl` file. Rust tracing records fixed event types,
timestamps, numeric outcomes and durations. Inputs, raw errors, credentials,
command bodies, SSH frames and model responses are excluded. Coding history,
notes, uploaded files and model context are separate and retain content you
submit. Never put passwords or recovery phrases in prompts, commands or notes.
Monitor disk usage and archive logs while the server is stopped.

## Library

Dashboard shows counts, storage and session activity. Library searches
prompts, responses, Bash calls, output, notes, captions, and UTF-8 text.
Upload a file up to 8 MiB. Binary files and text over 1 MiB are stored
under the provider's files directory. Large library text uses an 8192-character
search preview. Use Album to index long books. There is no image OCR.

```bash
supercode store --caption '#design landing page' screen.png
supercode search '#design'
supercode search --all '#design landing'
supercode search --all --provider openai --id 42
supercode search --all --provider openai --id 42 --tags '#design #approved'
supercode search --all --provider openai --id 42 --output restored.png
```

`/search TERMS` searches the current project and provider. `/library TERMS`
or **All projects** searches all provider databases. Results include their
project and provider. IDs are local to each provider database. Text uses
FTS5 word prefixes. Hashtags match whole labels. Use space-separated
hashtags in text or add them manually on a record. Changing manual tags
leaves embedded tags intact. The agent uses these same commands through
Bash. Cross-project results can become context for the active provider.

## Agent progress and estimates

For new runnable projects, Supercode defaults to a Makefile with `make run`,
`make start`, `make end` and `make test`. Explicit user instructions take
precedence. A one-shot CLI can use `start` as an alias for `run`.

The web Dashboard polls local SQLite every two seconds while open. It shows
the selected session’s latest task in its current folder, including cumulative
tokens, input, output, API responses and estimated USD, KRW and HKD costs.
Numbers update after provider responses. A dash indicates missing breakdowns
or older records. Partial totals include only reported values. Refreshing the
dashboard does not call a model.

Each model response reports input, output and cumulative task tokens.
The CLI sends progress to stderr. Supported OpenAI models use standard
[model prices](https://developers.openai.com/api/docs/models/gpt-5.4-mini)
with cached input priced separately. Estimates exclude additional fees and
discounts. Unknown prices show as unavailable. Currency conversions use
[ECB reference rates](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html)
from 2026-12-23. To override, export `SUPERCODE_KRW_PER_USD` and
`SUPERCODE_HKD_PER_USD` before starting Supercode.

`SUPERCODE_TASK_BUDGET_USD` optionally displays the estimated amount left
in a task budget. This is informational and does not stop execution.
The remaining token count comes from the provider's rate-limit header.
Check the provider's billing dashboard for account credit.

To continue an interrupted job in the same folder and provider, use
`supercode run --resume "continue"` or type `계속` in the same session.
SQLite records tool starts, outcomes, review feedback, retries, checkpoints
and reported usage. The agent receives the original goal and recent
progress, including a warning to check for changes after an interrupted
command. It cannot recover unreported usage or resume a process mid-command.
Keep the local database private. Command results can include sensitive data.

### Agent commands

| Command | Behavior |
| --- | --- |
| `/goal TASK` | Start a coding goal pinned to this session and directory. A blocked or interrupted goal stays paused until you continue. |
| `/goal`, `/goal status` | Check the saved goal without a model request. Use Ctrl+C/Z or the web Cancel button during execution to pause. |
| `/goal resume` | Resume the pinned goal even after another conversation turn. Reuse its progress and usage ledger. |
| `/goal clear` | Unpin the goal locally, keeping files and history. |
| `/team TASK` | Two parallel model requests review design and tests. One editor uses their suggestions and runs Bash. This adds provider usage. |
| `/checkpoints` | Show the latest ten local checkpoints for this folder and session. |
| `/undo [ID]`, `/redo [ID]` | Reverse or reapply one edit group. Omitting the ID selects the most recent checkpoint. |
| `/ui-test` | Run the installed project Playwright tests with failure traces, or use the project's `make test-browser` target. No automatic install. |
| `/mcp list`, `/mcp call NAME JSON` | List or invoke tools on the explicitly configured local MCP server. |

At Git roots with a regular `.git` directory, agent edit and artwork steps
capture private trees under `checkpoints/` beside the provider database.
They include tracked and nonignored untracked regular files. Symlinks,
common secret filenames, build folders and files over 8 MiB are skipped.
The snapshot limit is 128 MiB. Keep this directory private as filename
filters cannot identify every secret. No branch or staging changes are
required. Restore checks the captured tree and patch before writing files.
Changes outside the captured set, running processes and external side effects
cannot be undone. Avoid concurrent edits during a command.

For local MCP, set `SUPERCODE_MCP_COMMAND` to a JSON array with an absolute
executable path and arguments before starting Supercode. Only configure a
trusted executable. Each explicit request starts a fresh stdio process
with a reduced environment and a 30-second deadline. Remote clients with
console access can invoke these tools. Responses are limited to 1 MiB.
MCP commands are user-driven and do not send their results to the model.

Set `SUPERCODE_MAX_REQUESTS` to cap model HTTP attempts per task, including
retries, reviews and resumed work. `SUPERCODE_MAX_TASK_USD` pauses new model
requests after reported estimated cost reaches the threshold. Unknown
prices block calls under this option. In-flight calls can exceed it.
These controls apply to the coding loop. Separate commands, external
services and image generation are outside this budget. Increase the limit
before resuming a paused task. After three consecutive failed checks,
the next model step is asked to revise the plan using the observed failures.

### Coordinating workers

In interactive web and desktop coding tasks, a model with function tools
can ask a question with two to four answers. The requesting worker waits
for up to 15 minutes. Reopen the running session to answer. Choices apply
only to that question and never authorize a command. The limit is three
questions per turn. Pending questions expire if the backend stops.

For natural-language Master goals, the planner can request a small JSON
result from a prerequisite SSH node. The node must finish verification
successfully. Review the sender, recipient and exact content before sharing.
Declining leaves the dependent task blocked. Approved results are saved
centrally and included as untrusted data in the recipient's model input.
A result is limited to a 512-byte object. This does not copy project files.
Use independent numbered assignments when no result sharing is needed.

The Vibe Shell footer shows reported tokens and estimated USD for the
current batch. Hover for request attempts and currency estimates. A plus
sign indicates incomplete reporting. Master planning and workers share
the request allowance. Setting a token or cost threshold serializes model
requests within the batch so that the next call checks the last reported
usage. A final response can exceed either threshold.

### Local tools and recovery

- Type `/todo` or `/progress` in the session to see completed and failed
  steps, unfinished items, and token counts from SQLite without a model call.
- Place project skills in `.agents/skills/NAME/SKILL.md` or `.supercode/skills/NAME/SKILL.md`.
  Use letters, digits, hyphens and underscores for names. The prompt lists
  up to 32 paths. The agent can read relevant instructions with Bash.
- Model commands default to 120 seconds with up to 600 seconds on request.
  Inspections have a 10-second limit. Timeout stops the command group and
  returns partial output. For output above 32 KiB, the agent can inspect
  the full temporary log during that turn. Direct shell commands keep their
  existing behavior.
- After a context overflow, Supercode retries inference with the request,
  checkpoint and recent evidence. A second overflow stops the turn with
  progress saved. The retry does not execute previously completed tools.
- CI blocks paid test targets. Run `make test` for local regression tests.
  The Rust coding test uses scripted provider messages and a real compiler.

## Memory and the Bash loop

```bash
supercode memory plan 'Run tests before changing the parser'
supercode memory plan
supercode memory
```

Use `memory --local` for the Ollama database. In the console use
`/memory` or the Notes tab. Notes are arbitrary text scoped by
project directory and provider. The browser accepts up to 12 MiB per request.
The first 16,000 characters of serialized notes go to the model. The agent
can read or save more through `"$SUPERCODE" memory` in Bash. Keep secrets out.

- Bash is the only model tool. Each call returns status and output for the
  next iteration. The model is instructed to inspect project instructions,
  plan, act, test, and record progress. For coding requests a separate
  tool-free model call checks a proposed answer against Bash results. A
  successful verification call must come from this turn. A missing check
  or unfinished feature sends the task back to Bash. A genuine blocker,
  refusal, repeated identical command or repeated replies without action
  can stop the loop. This review is a model judgment and can miss defects.
- Long sessions automatically summarize older work after roughly 96 KB
  of history when a recent tool or turn boundary is available. Checkpoints
  are stored with SQLite session events. Recent exchanges and the current
  goal stay in context. Full history remains searchable. Use
  `supercode run --resume "continue"` in the same project and provider.
  Review and summarization calls consume model usage.
- For visual assets, Bash can invoke
  `"$SUPERCODE" generate-image --provider openai 'original pixel art forest'`.
  OpenAI, Gemini and Grok use their own image APIs. This can incur extra
  charges. The command prints a new filename in the current directory.
  Use Setup or a private .env file for credentials because the agent's
  Bash environment excludes provider keys. Export `SUPERCODE_IMAGES=0`
  before starting Supercode to disable this helper.
- OpenAI Responses uses JSON with `store: false`. A three-second HTTP/3
  probe selects QUIC or HTTPS over TCP. The retry policy
  retries transient model failures up to ten times with jitter and limits timeout
  retries to three. Backoff is cancellable. Completed Bash commands are never
  replayed by this policy. The Makefile sets the reqwest HTTP/3 build flag.
- SQLite stores sessions, packed Cap’n Proto events and project notes in
  `~/.supercode/history.db` for OpenAI, `~/.supercode/local/history.db` for Ollama or
  `~/.supercode/<provider>/history.db` for the other services. Migrations
  run transactionally on startup. Each turn appends timestamped JSONL
  events beside the database. Resume rebuilds the transcript from SQLite.

## Development

### Local Mac acceptance tests

`make benchai` runs a synthetic 1,028-file Python project twice with local
Ollama `muse-glimmer-1.5:30b`, once through local Bash and once through an
isolated SSH peer. Install the build dependencies, Python 3 and the npm
dependencies in `rust/` first. No cloud key is needed. The advisor is off.
Each attempt has a 24-request limit and a 15-minute timeout.

The task identifies three files to edit. After the agent runs the visible
check, a separate probe evaluates 205 prices, five legacy orders and seven
invalid inputs. The harness checks the other 1,025 original files for
changes and reports calls, tokens and elapsed time. This measures a focused
cross-module change in a large directory tree. It does not measure repository
discovery, long-running refactors or relative performance against other agents.

`make testai` runs four isolated cases using a local Ollama installation of
`muse-glimmer-1.5:30b` and two **billable** OpenAI `gpt-5.4-mini` tasks.
Install the normal build dependencies and run `npm ci` in `rust/` first.
Have Ollama running and export `OPENAI_API_KEY` in your local shell.
Never save a key in the repository.

Both models receive the same broken arithmetic script in Vibe Coding and
Vibe Shell. The latter routes node 01 through OpenSSH to an ephemeral
test peer on the Mac. Each case checks the original failure, independent
signed sums, preserved test file and saved edit and verification steps.
The runner disables the advisor, isolates home directories and withholds
the API key from the build and local model. Each OpenAI case allows up to
seven attempts with a USD 0.05 threshold checked before the next request.
A final response can exceed that threshold. The target rejects CI and
GitHub Actions environments and runs separately from `make test`.

Use `make test-ollama` and `make test-model-openai` to compare the same
small arithmetic repair in isolated temporary folders. The second target
requires an exported OpenAI key and incurs charges. It limits the task to
six requests and checks a USD 0.10 threshold before each call. Both targets
disable the advisor and refuse CI runs. Neither is part of `make test`.

Run `make test-phonebook-live` to give the OpenAI agent an empty Rust project
directory and independently check its generated tests, persistent contacts,
lookup and deletion. This billable test executes model-generated code.

Run `make test-agent-live` to exercise the CLI with a real OpenAI model.
The test reads an exported `OPENAI_API_KEY` or maps `OPENAI_API_CODE` to that key
for the test process. It uses billable requests and runs model-selected Bash
commands with your account permissions. Use a disposable environment.
The temporary project and home directory keep test files and SQLite history
separate from your usual sessions. The test checks for a failing reproduction,
a passing rerun, correct movement across 713 cases and regression tests
that catch both boundary defects. This test runs separately from `make test`.

Run `make` for help. Use Node 22+ and `npm ci` before testing.
The console components live in `frontend/src`. Trunk compiles them to WebAssembly before Cargo embeds them in the backend. Run `make web` to build the console and regenerate the checked-in JavaScript integration bundles. Use `make build` before running Cargo directly on a fresh checkout.

- `make test-desktop` launches WebKit against a disposable desktop backend (`npx playwright install webkit` first).
- `make package` builds the Rust frontend, backend and Tauri shell for the host Mac.

- `make test` runs Rust unit tests, a mock model, disposable HTTP/3 and web
  integration tests, schema migrations, credential checks and signal tests.
- `SUPERCODE_TEST_LARGE=1 make test` adds a 500 MiB streamed upload and seek.
- `TEST_WEBKIT=1 node scripts/test-ime.mjs` checks the xterm composition overlay
  in Chrome and WebKit with simulated delayed SSH echo and CJK candidate events.
- `make test-browser` uses local Chrome, Playwright and a disposable SSH
  server to verify two browser contexts, fonts, Korean input, light mode,
  session restore, approval prompts and a simulated screen capture.
  The test uses temporary credentials and does not call paid model APIs.

## License

Supercode is licensed under the [MIT License](LICENSE).
Bundled [fonts](web/fonts/CREDITS.txt), [xterm.js](web/XTERM-LICENSE.txt),
[Motion and Three.js](web/MOTION-THREE-LICENSE.txt) retain their own licenses.

### Execution controls

Supercode checks submitted shell text before running agent commands,
explicit Bash commands, service probes and project terminal input. It
rejects common destructive operations such as file removal, truncation,
unprotected moves and destructive Git resets. If a command is rejected,
the agent can continue with a safer approach. Prefer a fresh output path
and keep a backup before replacing content.

This text check can reject harmless examples and miss dynamically
constructed commands, programs launched by scripts or destructive
redirections. It cannot protect every file. SSH sessions and external
MCP tools have their own execution paths. Use a disposable project copy
for unfamiliar tasks and keep independent backups.

- In **Setup**, enable **Ask before each AI Bash command** and apply.
  New web and desktop tasks then show the exact command for one-time
  approval. Declining or waiting five minutes pauses the task. The default
  is automatic execution. This setting does not apply to CLI turns,
  explicit shell commands, SSH or provider requests.

- Use `/scope src/lib TASK` to include nested instructions from the root
  through that directory. Select `/agent NAME TASK`, `/command NAME TASK`
  or `/skill NAME TASK` for a workspace profile. Agent and command profiles
  are Markdown under `.supercode/agents` and `.supercode/commands`.
- `SUPERCODE_CONTEXT_BYTES` sets the history compaction threshold in bytes
  (default 96000, minimum 8192). `SUPERCODE_MAX_TASK_TOKENS` stops new
  requests after reported tokens reach the threshold or usage is unknown.
  An in-flight request can exceed the threshold.
- Set `SUPERCODE_DISABLE_AGENT_BASH=1` to refuse model shell calls. Set
  `SUPERCODE_AGENT_NETWORK=deny` to block sandboxed child networking on
  macOS. Linux also isolates networking when deny is requested.
  These controls do not restrict explicit `!` commands or provider requests.
- Vibe Coding and Vibe Shell stream live previews through an authenticated
  read-only POST subscription. Responses API and Chat Completions streams
  use SSE. Native Ollama uses NDJSON. Plain JSON replies still work.
  The feed shows the latest 4 KiB of public text, counts for structured
  actions and byte counts for Codex CLI and Claude Code CLI. Grok CLI uses
  its own `--output-format streaming-json` events to show startup, progress
  and public answer text. It requires a successful end event and exit before
  accepting a command. It never falls back to a Grok API key. Internal assessments,
  raw tool arguments and reasoning stay out of the feed. Only completed
  calls enter the agent loop. The server sends updates without a pacing timer. Slow clients catch up to the latest snapshot.
  Reconnecting requests the current snapshot without replaying the prompt.
  If a proxy buffers the feed, status reads also return the latest coding
  snapshot. The browser discards older updates. A stalled model can still
  leave gaps between updates.
  A transient stream failure retries the current inference once within the
  request budget. Partial tools are discarded. If a stream reports
  `credit_balance_exhausted`, check the provider's API billing or choose a
  local model in Setup. Reconnecting the browser cannot restore credits.
  Set `SUPERCODE_STREAM=0` to disable model streaming.
  Bash progress shows elapsed time and bytes. Opt in
  to the latest output line with `SUPERCODE_PREVIEW_OUTPUT=1` in trusted
  projects. Output may contain sensitive data.

### Local work and review

- Set `/hook before COMMAND` or `/hook after COMMAND` for local AI edits
  in the current session and folder. Use `/hook` to inspect or `/hook clear`
  to remove both. Treat these commands as trusted code. They run with
  normal Bash permissions, no extra folder grants, and a 30-second timeout.
  Hooks apply only to declared edit and artwork steps. A failed pre-hook
  stops the edit. A failed post-hook stops the task with the edit in place.
  Hook output stays out of the model conversation. Clearing the session
  removes its hooks. Workers in private copies use their own sessions.

- `/file {"op":"read","path":"src/lib.rs","line":1,"limit":30}` returns
  lines and a version. Use `/file {"op":"replace","path":"src/lib.rs","version":"VERSION","old":"before","new":"after"}`
  to replace one unique match. Re-read after any change. Text files must
  be regular workspace files up to 1 MiB. This direct command changes files.
- Use `/file {"op":"batch","edits":[...]}` with 1 to 32 full replace objects,
  one per file. The response returns versions in request order. All files
  pass validation before any write. Each replacement uses an atomic rename.
  If a later write fails, earlier writes roll back in reverse order unless
  changed again. Inspect any reported conflicts. A process crash can
  interrupt the group. Keep a separate backup for critical edits.
- `/archive ID` hides an idle server session without deleting its history.
  Switch away first. `/archives` shows archived IDs and titles for the
  current owner, project and provider. Use `/unarchive ID` to restore.
  Archived sessions still contribute to folder usage.
- `/fork` or `/fork N` creates a separate server session with a copy of the
  transcript through user turn N. The folder and project notes are shared.
- `/checkpoint-diff ID [PATH]` previews a checkpoint. Add a single
  relative path including any spaces to `/undo ID` or `/redo ID` for selective recovery. Unrelated changes are preserved.
- With Ollama at a Git project root, `/parallel TASK A || TASK B` runs two
  writers against private filtered copies. They share the parent request
  and token thresholds. Worker scratch directories are disposable. Their
  changes are proposals, never an automatic merge. In the web console,
  stop one worker independently. A completed proposal is saved immediately,
  even if its sibling is still working. The private copy is disposable.
  After completed edit calls, Supercode records a filtered Git snapshot.
  Use `/drafts`, `/draft ID` and `/recover ID [PATH]` to inspect and
  explicitly restore an interrupted writer’s last snapshot. Recovery refuses
  overlapping local edits. It cannot recover an in-flight command or
  excluded files. After interruption, use `/parallel resume`
  in the original session to restart unfinished workers from fresh copies
  of the current project. Completed reports and usage survive restarts.
  Use `/parallel resume N` with an ID from `/tasks` to select an older pair.
  Use `/parallel resume N 2` to restart only worker 2. Unselected unfinished
  workers remain paused. Review or recover drafts before restarting.
  A plain `continue` also resumes the pair if it was the last unfinished
  task. Review prior proposals before restarting a blocked worker. Use `/proposals`,
  `/proposal ID` and `/apply ID`. Changes to overlapping files block the
  merge. Review new files carefully, particularly generated build artifacts.
  A successful merge gets its own undo checkpoint.

### Background project server

In Vibe Coding or the interactive CLI, ask to start the project server in
the background. For a foreground command such as `make run` on port 3000,
you can also type these commands directly without an AI call.

```text
/server start 3000 make run
/server status
/server logs
/server restart
/server stop
```

On macOS, Supercode also watches common foreground launchers such as
`make run`, `cargo run` and `npm run dev` in the project sandbox, including
explicit `!` runs. Once their process group opens a local IPv4 listening
port, the session takes over the process and returns control. Builds without
a listener still wait for completion. Use the explicit wrapper above for
custom launchers or to return while the project is still compiling.

In Vibe Coding, the AI can also supply `background_port` with a foreground Bash command
in its verification step. In the web console, the session shows the port,
a log viewer, Restart and Stop. Restart interrupts only this session’s managed
process, waits for the port to become available, then repeats the original
launch command in its original directory. Use a fixed port and a repeatable
foreground command. Stop discards the launch command. If the process exits, its exit code and recent
output remain available until you dismiss it or start another server.

The start command checks the server machine’s loopback port for up to two
seconds. "Starting" means the process is still running but the port is not
ready. "Listening" confirms a TCP connection, not application health.
The session keeps the last 64 KiB of output. Each session owns one managed
server until stopped, unloaded or Supercode exits. This does not expose
a new remote URL. For an existing detached launcher use `!make start`
and its own stop command instead.

### Project terminal

Use a foreground command in the interactive CLI or a server session.
The terminal stays attached to its session while you switch tabs or
reconnect to the same running server. It uses the project sandbox.

```text
/pty start exec python3 -i
/pty send print(6 * 7)
/pty resize 100 30
/pty read
/pty interrupt
/pty stop
```

Read returns the last 64 KiB and running or exit status. Send appends a
newline. Interrupt sends Ctrl+C. Stop closes the terminal. Use one terminal
per session, up to eight per process. Stop it before switching folders,
archiving the session or changing providers. A server restart ends the
terminal. Terminal input and output stay out of the model transcript.
Avoid entering secrets, as input may be echoed in the replay buffer.

### Live updates and application checks

Use **Update task** during a running web coding task to send a correction.
Supercode journals the text, discards obsolete pending actions and includes
the update in the next inference and completion review. Running commands
are allowed to finish. Use **Cancel** for immediate interruption.

`/service-test` runs a short-lived foreground server, waits for a readiness
command and propagates the test exit status. Keep the service in the
foreground with `exec`. Use an isolated loopback port. The example requires
Python and curl in the execution environment.

```text
/service-test {"start":"exec python3 -m http.server 8099 --bind 127.0.0.1","ready":"curl -fsS http://127.0.0.1:8099","check":"python3 -m unittest"}
/ui-probe {"url":"http://127.0.0.1:8099","steps":[{"action":"click","selector":"button"},{"action":"expect","selector":"main","value":"Saved"}]}
```

For a PR walkthrough, add `"video":true` to a local `/ui-probe` request.
Supercode asks before recording the test page in a disposable browser context
and writes a uniquely named H.264 MP4 in the project after a successful probe.
Install FFmpeg with libx264 on PATH. Recordings are silent and limited to 128 MiB.
Web sessions also save a private copy in Album under `#demo`. Open Supercode
through your remote server address to copy a link usable by browsers signed
in as the same owner. Use test data. Review the file
before sharing it. No recording is published or merged automatically.
With `"browserCache":true`, the one-time approval also allows the command
to read the default Playwright browser cache on macOS or Linux.
The project still needs the Playwright package.

The browser probe requires Playwright and Chromium accessible inside the
project sandbox. Optional start and ready fields have the same meaning
as above. Use `click`, `fill`, `press`, `check` (boolean) and `select` (option value).
Assert visible text with `expect`, a form value with `value` or a visible
element with `visible`. At least one assertion is required. Add a `frame`
selector to target an iframe. Use `role` and `name` instead of `selector`
to verify accessible names. A step can specify a dialog such as
`{"type":"confirm","message":"Save?","accept":true}`. Unexpected dialogs
are dismissed and fail the probe. Set `trace` to true for step numbers,
actions and elapsed milliseconds without selectors or form values. JavaScript exceptions, console errors and HTTP
failures fail the check. Use a synthetic app without secrets. The agent can
receive a screenshot on success. No automatic browser installation occurs.
