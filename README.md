<p align="center">
  <img src="assets/supercode.png" width="540" alt="Supercode — Autonomous Coding Agent">
</p>

# Supercode · On-device autonomous coding agent

Describe a working result in the terminal, browser or desktop app. Supercode edits the selected project, runs tests, investigates failures and checks the result. A local SQLite journal lets you resume an interrupted task.

Use [Ollama](#run-locally-with-ollama) for on-device inference. The Dashboard shows local and cloud usage separately. Cloud providers receive task context when you select them.

> [!IMPORTANT]
> **Cloud Advisor is enabled by default for Ollama.** With a key saved in Setup, repeated failures can trigger one paid consultation per goal using predefined technology and error labels. For local-only inference, select an installed local model and turn Advisor off in **Setup → Ollama** or set `SUPERCODE_ADVISOR=off`. See [Advisor settings](rust/README.md#ollama-presets-and-optional-cloud-advisor).

> [!WARNING]
> Model-generated Bash can change files in the project and use the network by default. Keep secrets out of the workspace. Explicit shell commands and SSH use the signed-in account's permissions. Use a disposable environment for unfamiliar projects.

## Working on a coding task

Ask for a runnable result and describe what should work. Supercode uses Bash to edit files, run tests and drive tools such as Playwright when installed. The progress bar shows the current step. Use **Ctrl+C** or **Ctrl+Z** during an interactive task on macOS or Linux to cancel it and return to the prompt. Desktop and web chat also have a **Cancel** button. Previous edits and session logs are preserved. For coding requests the agent reviews its proposed result against command output and can continue work automatically. Reviews and SQLite session summaries use additional model calls.

Resume an interrupted task from the same project with `supercode run --resume "continue"`. Use the same provider. See [memory and the Bash loop](rust/README.md#memory-and-the-bash-loop) for checkpoint behavior and stopping conditions.

For visual projects Supercode can generate original images through Bash with OpenAI, Gemini or Grok. Provider charges may apply. Set `SUPERCODE_IMAGES=0` in the process environment to disable the image helper.

## Release binaries

Download the desktop or CLI archive for your system from [GitHub Releases](https://github.com/leejw51/supercode/releases). Compare its SHA-256 hash with the release checksums. Extract the entire desktop archive and keep the two executables together.

| System | Desktop | CLI |
| --- | --- | --- |
| macOS 14+ on Apple Silicon | Open Supercode.app from the DMG or ZIP | `supercode` |
| Windows 11 x86_64 or ARM64 | Run `supercode-desktop.exe` with WebView2 installed | `supercode.exe` |
| Linux x86_64 or ARM64 | Run `./supercode-desktop` on Ubuntu 24.04 with WebKitGTK 4.1 | `./supercode` |

On Windows, install Git for Windows for Bash. Set `SUPERCODE_BASH` to the full path to `bash.exe` if installed outside the default location. Windows OpenSSH prompts directly in the terminal. The Windows server defaults to loopback. For a remote listener, specify a concrete local IP with `--bind` after configuring an owner.

On Ubuntu, install `libwebkit2gtk-4.1-0`, `libayatana-appindicator3-1`, `libxdo3`, and `openssh-client` for the desktop app. The standalone CLI supports `supercode run` without a desktop. The desktop app opens a local session without wallet login on every platform.

## macOS desktop

Open **Supercode.app** to start a local workspace in `~/Supercode`. No wallet or login is required. Use **Setup** to select a model provider. The app starts its own backend on a free port on `127.0.0.1` and closes it on quit. It does not start HTTP/3 or Tailscale.

The desktop app uses a separate session directory at `~/.supercode/user/desktop`. Provider settings are shared with the CLI. The wallet-backed SSH password vault is unavailable in desktop mode. The browser server still requires authentication.

### Build the app

On macOS 14 or later with Xcode, stable Rust, and Node.js 22 or newer, run these commands from the repository root.

```bash
brew install capnp trunk
rustup target add wasm32-unknown-unknown
cargo install tauri-cli --version 2.12.4 --locked
npm ci --prefix rust
make package
```

The local build is ad-hoc signed for the build machine’s architecture. Find `Supercode.dmg`, `Supercode-macos-apple-silicon-arm64.app.zip`, `supercode-cli-macos-arm64.tar.gz` (Apple Silicon), and `SHA256SUMS` in `rust/dist/`. The desktop packages include the Tauri shell and Rust backend with the Leptos WebAssembly console embedded. No separate server process needs to be started manually.

## Install the CLI from source

You need a recent stable Rust toolchain with Rust 2024 support, Bash, Make, C build tools, the Cap’n Proto compiler, and Trunk. The web console also uses OpenSSL 3 for certificate setup. Browser bundles are included, so building the executable does not require Node.js.

On macOS, run these commands from the repository root.

```bash
brew install capnp trunk
rustup target add wasm32-unknown-unknown
make install
export PATH="$HOME/bin:$PATH"
supercode --help
```

The executable is installed at `~/bin/supercode`. Run it from the directory you want it to work in.

## Run a development server

On macOS or Linux, set `SUPERCODE_WORK` in the repository root’s ignored `.env` file to an existing directory. For example, use `SUPERCODE_WORK="$HOME/projects/demo"`. Relative paths start at the repository root. The launcher reads only this setting from that file. For Tailscale, `make -C rust cert` reads the optional `SUPERCODE_TAILSCALE_PORT` from the same private file (default 9443). Keep `.env` out of Git.

- `make start` builds the optimized release binary and starts it in the background. It prints the Tailscale HTTPS URL and diagnostic IP URL when the server reports them, including on repeated starts. The first run installs Python Supervisor in a private virtual environment using Python 3, venv and pip.
- `make stop` stops only this checkout’s supervised server. Use `make stop && make start` after changing code or the working directory.

Supervisor restarts unexpected exits. Logs are under `.supercode/run/`. Existing sessions can restore their saved folders. If another server is using the default port, choose a free one with `SUPERCODE_BIND=127.0.0.1:18743 make start`.

## Use a signed-in CLI

Install the official CLI on the machine running Supercode. Sign in with your own account in its terminal. Use a personal host, since web users with access to that host can consume its account allowance.

| Setup option | Host login | Terminal provider |
| --- | --- | --- |
| Codex CLI | `codex login` | `codex-cli` |
| Claude Code CLI | `claude auth login` | `claude-cli` |
| Grok CLI | `grok login` | `grok-cli` |

In **Setup**, select the CLI and choose **Check login**. Codex CLI and Grok CLI automatically list models from the installed CLI. Pick a model or keep `default` to let the CLI choose, then click **Save & activate**. **Load models** refreshes the list. You can also enter an ID manually. A successful account check does not guarantee quota or model access.

Under Ollama, you can choose a CLI as the cloud advisor and select its model separately. From a terminal, try `supercode run --provider codex-cli "Explain this project"`.

These text-only providers invoke the installed CLI with a fresh working directory and pass the task context on standard input. Supercode handles Bash commands, approvals and SSH. The CLI manages its own credentials. Supercode does not pass API keys to the CLI or retry failed CLI requests through its API providers. The vendor receives cloud requests. Plan limits, additional charges and vendor retention policies may apply. Reported tokens are counted without an API price estimate.

## Quick start with OpenAI

### What to prepare

- An OpenAI API key for model requests.
- For web access, the public `0x` address of a dedicated, unfunded [Cronos EVM Mainnet](https://github.com/cronos-labs/cronos-mainnet) wallet. Supercode signs a login challenge locally. You do not need CRO or an on-chain transaction.

The web console derives the first EVM account (`m/44'/60'/0'/0/0`) from an English BIP-39 recovery phrase. Use a wallet created only for Supercode. If you do not have one, omit `OWNER_WALLET` and generate a wallet during [web setup](#use-the-web-console).

### Configure `~/.supercode/.env`

Create or edit the private configuration file in your home directory. These commands preserve existing settings.

```bash
mkdir -p ~/.supercode
chmod 700 ~/.supercode
touch ~/.supercode/.env
chmod 600 ~/.supercode/.env
nano ~/.supercode/.env
```

Add or update the following lines in the file. Replace the placeholders before saving. Supercode reads this file directly, so you do not need to source it.

```dotenv
export OPENAI_API_KEY=
export OWNER_WALLET=0x...
```

- **`OPENAI_API_KEY`** — paste your API key after `=`. Keep this file private and outside your repository.
- **`OWNER_WALLET`** — replace `0x...` with your Cronos EVM Mainnet public address (`0x` followed by 40 hexadecimal digits). Never put a recovery phrase or private key in this file.
- **`OWNER_PQ_KEY`** is set automatically. Leave it out on first setup. After the first verified web login, Supercode saves the owner address and the SHA3-256 fingerprint of the wallet’s ML-DSA-65 public key. Preserve both values when editing an existing configuration.

From a trusted project directory, run a task without starting the server.

```bash
supercode run --provider openai "Run the tests and explain the first failure."
```

For browser access, follow [Use the web console](#use-the-web-console). Setting `OWNER_WALLET` changes the default listener to all IPv4 interfaces, so specify `--bind 127.0.0.1:8743` to keep the server local.

## Run locally with Ollama

With [Ollama](https://ollama.com/) running locally, Supercode checks for installed models on startup. It prefers `muse-glimmer-1.5:30b` when available. Explicit CLI and saved provider or model choices take priority. If no eligible local model is detected and no provider was selected, the default remains OpenAI. Use `--local` to require Ollama.

```bash
ollama pull qwen3:1.7b
SUPERCODE_ADVISOR=off supercode run --local "Find the test commands for this project and explain what each one checks."
```

To continue the conversation interactively, run `supercode run --local --resume`. Local inference still gives Bash access to your files and network.

Supercode supports OpenAI, Claude, Grok, Gemini, and Ollama. See [provider configuration](rust/README.md#providers) for environment variables, model selection, and where saved keys are stored.

## Use the web console

Start a server that listens only on this machine.

```bash
supercode --bind 127.0.0.1:8743
```

1. Follow the [certificate and sign-in instructions](rust/README.md#web-console) before opening `https://127.0.0.1:8743`.
2. On first use, enter the one-time setup code from the server terminal. If you set `OWNER_WALLET`, sign in with the matching dedicated wallet. Otherwise, generate one and back up its recovery phrase privately. Never use a wallet that holds funds.
3. Open **Setup** to choose a provider and model. To connect from a second terminal, run `supercode client`.

**Use a private browser profile.** After wallet login, the browser automatically saves the encrypted phrase in local storage with a non-exportable key in IndexedDB. The saved login has no expiration. After a restart or cookie expiry, reload to sign a new challenge automatically. Anyone using that browser profile or running scripts on that origin could access your wallet and server. Use a dedicated empty wallet. Sign out or clear site data to forget this device.

**Keep the explicit loopback address for local use.** Once an owner is registered, starting the server without a bind override listens on all IPv4 interfaces by default. Anyone with authenticated access can run commands as the server account.

## Vibe Shell preview

Open **Vibe Shell** directly from the main menu or use the shortcut in **SSH** for a live grid of up to 64 SSH tabs. Click the body of a live tile to type at the current zoom. Click its number or title to center the terminal and start typing. Click the title again to restore the previous view. Click another tile to switch input or click the background to release focus. Use **↗** for full screen and **Grid** to return. **Duplicate** opens a separate standard login on the same machine. The new session starts in the saved folder and does not inherit administrator privileges.

Node numbers refer to positions in the current grid. The copy icon returns the full session GUID. **Fit** places Master beside the terminals in landscape and above them in portrait. Use **Horizontal** for a grid or **Vertical** for a single stack. Scroll over a monitor for its terminal history and over the background to zoom. **Back to SSH** keeps connections open. **Close all SSH sessions** asks before closing every SSH tab, including hidden sessions.

Choose **2×2** or **3×3** and select a standard SSH session to fill a grid. The original occupies the first square. Additional squares use independent logins and persistent IDs. Opening the grid reattaches live sessions and connects offline standard nodes. Click **Offline** to retry a tile in place. **Default folders** returns idle Bash and Zsh prompts to their own GUID directories, runs `pwd` and reports how many paths were verified. Select an **Auth** tile to complete authentication. Resizing reuses matching sessions. **All** shows the other tabs again without closing any connections.

Master and SSH workers use the provider and model shown in the header when you start a batch. Selecting a cloud provider sends project context and command results to that provider and can incur charges per node. For a local demo, choose an installed Ollama model in **Setup** and turn Advisor off. Click **QUICK START** with four standard nodes in positions 1–4. It connects every offline non-admin session in the visible grid and waits for SSH login before dispatching to the first four. Approve host keys and passwords when prompted. The four assignments cover Rust MPSC channels, quicksort, a sliding window and binary tree insertion and inversion. Each needs Rust, Make and the isolation tools below. Each worker moves its idle Bash or Zsh terminal to its GUID directory first. On a fresh node it creates a Makefile and a Rust demo, then tests the model's implementation with `make test && make`. Quick Start supplies four assignments to the same coding loop as a regular task. It uses the existing workspace and reports failed checks without substituting a bundled solution. Look for **4/4 verified**. Click a terminal and type `make` to run the demo again. Master runs on a separate SSH channel in the node’s GUID folder. An active interactive shell keeps its working directory and any unfinished input.

For a goal with ordered steps, try “Check the API on node 1 first. Only if it passes, run the client smoke test on node 2.” When the planner declares a dependency, the controller waits for every prerequisite to verify. Failed or stopped prerequisites block downstream tasks. Independent nodes can continue. Each node needs its own project files. Ordering does not copy code between machines. Numbered assignments run independently.

For a shared goal, ask Master to reserve one node for an end-to-end check, for example “Check the API and client independently, then run the existing integration suite on node 3.” When the planner designates an integration node, it waits for all assigned peers. Its last SSH command must be a successful verification step. The node must already have the inputs it needs. A successful exit confirms the selected check ran successfully. Review the terminal to confirm its coverage.

For a single node, Master passes your request through unchanged. For automatic distribution across multiple nodes, the selected AI sees current inventory labels and up to three short prior assignments per candidate, their outcomes and previous batch participation. It chooses the relevant projects, including for follow-ups like `run`. Use `run all` to explicitly target all available nodes. Use `01: run` for node 01 alone or `01,02: run` for both nodes. The agent chooses one detected launch command, such as `cargo run`, `make run`, or `./demo`. The terminal keeps the program output and exit status. Supercode skips tests, edits, automatic repairs and follow-up commands for bare runs. When the launcher is unknown, the agent can inspect the project to select one. Use `01: run tests` or `01: run and fix errors` for a full coding task.

With Ollama selected, all workers in a custom Master request share a limit of one automatic Cloud Advisor consultation. The first eligible stalled worker receives the advice. Other workers continue locally. Include `no advisor` or `로컬만` in the Master goal to opt out for that request. A bare run does not consult an advisor.

Vibe Shell shares the Vibe Coding agent loop. For example, try `01: Find why the import fails, fix it and verify with the project's own checks`. The worker chooses Bash commands based on the current files, installed tools and previous results. It can inspect the entry point, edit code, debug failures and rerun relevant checks. Quick Start has its own four-node demo flow.

The controller runs Bash through SSH inside the assigned project. For coding tasks the worker can use the first 4 KiB of the first eligible root guidance file in this order — `AGENTS.override.md`, `AGENTS.md`, `CLAUDE.md`. Treat these files as project hints. Keep secrets out of them. Long command previews retain the beginning and end of both output streams. The agent has no direct SFTP access or SSH credentials.

Use `01: /plan Add CSV export` to inspect the project without making changes.
Follow with `01: /build` to implement and verify the plan on that node.
In a local terminal use the same commands without the node number.
[Run the Mac-only live model tests](rust/README.md#local-mac-acceptance-tests)
with `make testai`. Two of the four cases incur OpenAI charges.

On macOS or Linux, run `supercode background --local "your task"` to get a job ID and
`supercode follow ID` to replay and follow its output. Use this for unattended tasks.
The worker has no interactive input. Closing the viewer leaves it running.
Output stays in a private file under `~/.supercode/jobs/` and can contain project data.

In Master, use `/retry` for failed or interrupted independent jobs in the latest batch.
Use `/retry 02` for the latest unfinished assignment on the terminal currently numbered 02.
Retry prepares a prompt for review before sending. Jobs with dependencies require a new plan.
A verified dependency can offer one small source file from the project root (up to 8 KiB,
Python 3 on both nodes). Review its contents and destination before approving. The receiving
agent can read the copy using its selected model. Existing files are never replaced.

**Choose who works on your goal**

| Master selection | Example prompt | What happens |
| --- | --- | --- |
| Auto assign | Build a Rust CLI and a separate Python example | AI checks project markers and tools, then distributes independent work across eligible nodes. |
| Node 01 | Run the project | Only the selected session receives the task. If it disconnects, reconnect it or change the selection. |
| Auto assign with numbered lines | `01: Build a Rust CLI`<br>`02: Write a Python example` | Only nodes 01 and 02 work. |

The selection stays in place for follow-up prompts. Return to **Auto assign** to use the full grid. Projects are independent. Files do not automatically move between machines.

For a custom task, follow these steps.

1. Connect to each trusted machine through SSH.
2. Type a goal directly into the square **Master** node. Click the prompt to type at the current zoom. Click the **MASTER** title to zoom in, then press Esc to restore your view without sending. The planner can use the signed-in, non-admin SSH sessions in the current grid. To target specific nodes, separate numbered assignments with newlines or commas, for example `01: bubble sort, 02: sliding window`. Other nodes stay idle, even after Quick Start. Unnumbered lines apply to each assigned node. Each worker uses a separate remote directory under `~/.supercode/user/<account>/vibeshell/<guid>/`. The GUID directory is the project root for both regular tasks and demos. Existing legacy subfolders are left intact. Manual SSH retains the permissions of the login account. Avoid aliases for the same host or shared storage.
3. Use **Shift+Enter** for a new line. **Enter** or **Run** authorizes autonomous edits and tests in those projects without per-command confirmation. The planner distributes assignments and manages up to 64 SSH nodes with up to eight active coding turns at once. Workers continue through build failures until verification succeeds, the user cancels, or a repeated failure or unavailable tool blocks progress. Each command starts in the approved folder.
4. Watch the command replay, exit codes and verification states. **Stop** interrupts one worker and **Stop all** interrupts the batch. Check remote state after an interruption before retrying. Closing an SSH channel cannot guarantee that every remote process stopped.

Workers reuse an authenticated OpenSSH connection through independent channels. The remote machine needs Bash and either Linux Bubblewrap or macOS sandbox-exec. Unsupported machines keep manual SSH access. Model inference stays on the server. The agent sees command output, so keep credentials outside the projects. No remote agent installation is needed.

Each account has one `vibeshell/queue.sqlite` under its workspace. The database tracks sessions, grid layout, zoom, folder bookmarks, batch IDs and state transitions. Closing the browser leaves live sessions on the backend. Standard Bash and Zsh sessions report folder changes through shell hooks. A server restart ends live connections. New standard SSH sessions and duplicates start in their own remote `~/.supercode/user/<account>/vibeshell/<guid>/` directory. Reconnecting restores the saved folder unless it was the remote home directory or an old demo directory. These reopen at the GUID root. After restart, unfinished batches require review and are never silently replayed.

**Folder access and AI privacy**

In Setup, additional folder access requires confirmation by default. An agent can request one Bash invocation with read/write access to one extra project directory. Check the folder, command and node before allowing it. If you turn off confirmation, only a folder explicitly named in the request can be approved automatically. Regular sandboxed commands do not gain persistent access.

System instructions prohibit disclosing secrets. Before submitting text to Ollama or a cloud model, Supercode checks for configured credential values and possible recovery phrases locally. A match blocks the request. Generic credential pattern checks are disabled for model inputs. Unconfigured keys, passwords, disguised secrets and text in images may reach the model. Keep secrets out of task inputs, logs and screenshots.

**History and privacy**

Master stores goals, assignments, project inventory labels, verification results and terminal state in the account’s `vibeshell/queue.sqlite`. Model messages, tool results and progress are stored by terminal GUID in `vibeshell/agent-history/history.db`. The databases upgrade automatically on open. Back up the account directory before upgrading. A newer schema requires a compatible version of Supercode.

Workers check current project files through SSH. Stored verification results are historical hints. Supercode no longer reads or writes the old remote checkpoint file. Existing remote checkpoints stay in place and are not imported. **CLEAR** removes the local agent history and checkpoints.

Drag a terminal header or the Master title to move it. **Fit** frames the current layout. **Arrange** returns visible nodes to number order. The controller saves positions with the SSH view. Use the AI badge to compare local, hybrid and cloud processing. It indicates AI routing only. Bash and SSH can still use the network.

Use the pencil beside a previous prompt to edit a copy in the input field, then choose **Run**. The terminal trash button clears that terminal’s saved output. The Master trash button clears prompts and summaries. Both keep AI memory. Use the top **CLEAR** button to erase all Vibe Shell history and AI memory, including hidden nodes.

Master prompts, summaries and terminal output are stored locally as unencrypted text in the account database until you confirm **CLEAR**. This includes echoed commands, generated code and any secrets a program prints. Keep sensitive material out of prompts and output. Input frames, SSH authentication replies and sudo approval values are excluded. Replay restores text, not a byte-for-byte interactive screen. History grows with disk use and reload time. **CLEAR** deletes history and previous batch records across the account without removing files, folders, saved credentials or live connections. It does not clear remote shell history or backups.

For supported interactive sudo requests, check the node and command in the approval dialog. Saving a password in the encrypted wallet vault allows one-click entry. Every request requires a separate approval, including simultaneous requests on the same host.

## Guides

- [Implementation plan](plan.md)
- [Feature inventory and acceptance tests](docs/features.md)
- [Interactive commands and coding workflows](rust/README.md#interactive-commands)
- [Images, clipboard input, and screenshots](rust/README.md#terminal-and-images)
- [Sessions and project directories](rust/README.md#wallet-workspace)
- [Web preferences and SSH](rust/README.md#web-preferences-and-ssh)
- [Local history and storage](rust/README.md#memory-and-the-bash-loop)

## Development

Use Node.js 22 or newer for web development and integration tests.

```bash
cd rust
npm ci
make test
```

Run `make format` from the repository root or `rust/` with rustfmt, Ruff, and the npm dependencies installed. It formats Rust, JavaScript, HTML, CSS, Python, and Bash sources and skips generated bundles.

Run `make web` after changing bundled JavaScript or CSS. Run `make test-browser` with Chrome installed to exercise the web console and a disposable SSH server. See the [development guide](rust/README.md#development) for additional tests.

## CI and release builds

Run `make test` from the repository root to run both `make test-unit` and `make test-integration`. [GitHub Actions](.github/workflows/ci.yml) reports these steps separately for pull requests and pushes to every branch. CI also checks the committed web bundles, four isolated OpenSSH projects, CLI permissions, desktop startup, Korean IME input, and Chrome and WebKit sessions against disposable SSH and AI fixtures. The session covers Quick Start, grouped reruns, cancellation, reconnects, layout restoration, prompt editing and history deletion.

Run `make test-vibe-ui` with Chrome and Playwright WebKit installed to check all three AI mode indicators, Advisor activity, drag, alignment and reduced motion. CI runs these checks without provider keys. Live model tests and real cloud billing are excluded.

Run `make package` to build the Tauri desktop app and standalone CLI for the host system in `rust/dist/`. Install the Rust, Trunk, Node.js and Cap’n Proto tools listed above and run `npm ci --prefix rust` first. Windows builds use GNU Make in Git Bash with the MSVC toolchain. Linux builds require the WebKitGTK development packages listed in the [Windows and Linux workflow](.github/workflows/release-platforms.yml). Local macOS builds also require the Tauri CLI.

Pushing a version tag such as `v0.1.0` on a commit reachable from `main` starts the [release workflow](.github/workflows/release.yml). It runs the tests, builds on native runners for all five targets, and verifies the package checksums before publishing a public GitHub Release. The [macOS workflow](.github/workflows/release-macos.yml) uses Apple credentials only during signing and notarization. Running either platform workflow manually produces Actions artifacts without publishing.

## License

Copyright 2026 Supercode contributors. Supercode is licensed under the [MIT License](LICENSE).

Bundled third-party components retain their own licenses. The [agent runtime notice](rust/web/AGENT-LICENSE.txt) covers adapted code. See the notices for [xterm.js](rust/web/XTERM-LICENSE.txt), [Motion and Three.js](rust/web/MOTION-THREE-LICENSE.txt), and [fonts](rust/web/fonts/CREDITS.txt).
