use crate::{EVENTS, SESSIONS, selected, switch_session};
use leptos::prelude::*;

#[component]
fn Header() -> impl IntoView {
    view! {
        <header>
            <div class="brand">
                <img src="/icon.svg" width="34" height="34" alt=""/>
                "SUPERCODE"
            </div>
            <span class="pill" id="status">
                "Private workspace"
            </span>
            <button id="tokenMeter" hidden=true aria-haspopup="dialog">
                <span class="meterSide"><i></i><span id="meterLocal"></span><b id="meterLocalCount"></b></span>
                <span class="meterSide"><i></i><span id="meterCloud"></span><b id="meterCloudCount"></b></span>
                <strong id="meterPrice" hidden=true></strong>
                <span class="meterTrack" aria-hidden="true"><i></i></span>
            </button>
            <div id="historyTools" role="group" aria-label="Export history">
                <button id="copySession" title="Copy history as plain text">"Copy"</button>
                <button id="saveSession" title="Save history as JSONL">"Save"</button>
            </div>
            <dialog id="meterDetails" class="sheet" aria-labelledby="meterHeading">
                <div class="sessionHeadingRow">
                    <h2 id="meterHeading"></h2>
                    <button id="meterClose" aria-label="Close">"×"</button>
                </div>
                <div id="meterRows"></div>
            </dialog>
            <span id="protocol">
            </span>
            <div id="tools">
                <select id="language" aria-label="Language">
                    <option value="en">
                        "English"
                    </option>
                    <option value="ko">
                        "한국어"
                    </option>
                    <option value="ja">
                        "日本語"
                    </option>
                    <option value="yue">
                        "粵語"
                    </option>
                    <option value="zh">
                        "简体中文"
                    </option>
                    <option value="cs">
                        "Čeština"
                    </option>
                    <option value="es">
                        "Español"
                    </option>
                </select>
                <button id="theme" aria-label="Light / dark" title="Light / dark">
                    "☼"
                </button>
                <button id="layout" aria-label="Vertical / horizontal" title="Vertical / horizontal">
                    "◫"
                </button>
            </div>
            <button id="logout" hidden=true>
                "Sign out"
            </button>
        </header>
    }
}

#[component]
fn Login() -> impl IntoView {
    view! {
        <main id="login" hidden=true>
            <div class="splash">
                <img class="bot" src="/bot.png" alt=""/>
                <strong>
                    "SUPERCODE"
                </strong>
                <span>
                    "CAUSEWAY BAY / 22°16′N 114°11′E"
                </span>
            </div>
            <section class="card">
                <div class="eyebrow">
                    "OWNER ACCESS"
                </div>
                <h1 id="welcome">
                    "Unlock workspace"
                </h1>
                <p id="intro">
                    "Sign a one-time challenge on this device."
                </p>
                <label id="pair" hidden=true>
                    "Host setup code"
                    <input id="code" autocomplete="off" placeholder="From your server terminal"/>
                </label>
                <label>
                    "Dedicated wallet phrase"
                    <input id="words" type="password" autocomplete="off" autocapitalize="none" spellcheck="false" placeholder="Enter your BIP-39 words"/>
                </label>
                <button id="generate" hidden=true>
                    "Generate a dedicated wallet"
                </button>
                <div id="backup" hidden=true>
                    <p>
                        "Back up these words privately before you continue. They are required for future logins."
                    </p>
                    <pre id="phrase">
                    </pre>
                </div>
                <p class="small">
                    "Use a dedicated wallet with no funds. Only enter words on your own verified server. The browser signs locally. Access grants unrestricted Bash on the host."
                </p>
                <p class="small" id="rememberHelp"></p>
                <button class="primary" id="unlock">
                    "Sign & connect"
                    <span>
                        "↗"
                    </span>
                </button>
                <div class="meta">
                    "secp256k1 + ML-DSA-65"
                </div>
            </section>
        </main>
    }
}

#[component]
fn Capture() -> impl IntoView {
    view! {
        <dialog class="sheet" id="screenSheet">
            <h2>
                "Ask about this screen"
            </h2>
            <img id="screenPreview" alt="Server screen"/>
            <textarea id="screenQuestion" placeholder="Question" rows="3">
            </textarea>
            <div class="row">
                <button id="dropScreen">
                    "Cancel"
                </button>
                <button id="askScreen" class="primary">
                    "Ask AI"
                </button>
            </div>
        </dialog>
    }
}

#[component]
fn Sidebar() -> impl IntoView {
    view! {
        <aside>
            <nav aria-label="Workspace">
                <button id="chat" class:active=move || selected("chat")>
                    "Vibe Coding"
                </button>
                <button id="vibeShell" class:active=move || selected("vibeShell")>
                    "Vibe Shell"
                </button>
                <button id="overview" class:active=move || selected("overview")>
                    "Dashboard"
                </button>
                <button id="records" class:active=move || selected("records")>
                    "Library"
                </button>
                <button id="notes" class:active=move || selected("notes")>
                    "Notes"
                </button>
                <button id="shell" class:active=move || selected("shell")>
                    "SSH"
                </button>
                <button id="setup" class:active=move || selected("setup")>
                    "Setup"
                </button>
                <button id="album" class:active=move || selected("album")>
                    "Album"
                </button>
                <button id="logs" class:active=move || selected("logs")>
                    "Logs"
                </button>
            </nav>
            <div class="asidefoot">
                <img class="bot" src="/bot.png" alt=""/>
                <br/>
                "Bash · unrestricted"
                <br/>
                "SQLite · local history"
            </div>
        </aside>
    }
}

#[component]
fn Chat() -> impl IntoView {
    view! {
        <section id="console" hidden=move || !selected("chat")>
            <div class="dock">
                <div class="rail" id="sessions" aria-label="Coding sessions">
                    {move || SESSIONS.with(|state| {
                        let (active,items)=state.get();
                        items.into_iter().map(|item| {
                            let id=item.id;
                            let chosen=id==active;
                            let title=format!("#{id} · {}", item.title);
                            view! {
                                <button class="chip" class:chosen=chosen class:busy=item.busy
                                    aria-pressed=chosen.to_string() title=title
                                    on:click=move |_| switch_session(id as f64)>
                                    {item.title}
                                </button>
                            }
                        }).collect_view()
                    })}
                </div>
                <button id="manageSessions" aria-haspopup="dialog" title="Manage sessions">
                    "Sessions"
                </button>
                <button id="clearSession" aria-haspopup="dialog" title="Clear this session’s history">
                    "Clear"
                </button>
                <button id="master">
                    "Master"
                </button>
                <button id="renameSession" aria-label="Rename session" title="Rename session">
                    "•••"
                </button>
                <button id="newSession" aria-label="New session" title="New session">
                    "＋"
                </button>
            </div>
            <div class="contextBar">
                <span class="small">
                    "Session workspace"
                </span>
                <button id="changeFolder">
                    "Change folder"
                </button>
                <button id="cwdButton" title="Change base folder">
                </button>
                <button id="modelQuick" title="Change model">
                </button>
            </div>
            <dialog id="sessionManager" class="sheet" aria-labelledby="managerHeading">
                <div class="sessionHeadingRow">
                    <h2 id="managerHeading">"Sessions"</h2>
                    <button id="closeManager" aria-label="Close">"×"</button>
                </div>
                <div class="sessionFilters">
                    <button id="openSessions" aria-pressed="true">"Open"</button>
                    <button id="archivedSessions" aria-pressed="false">"Archived"</button>
                </div>
                <div id="sessionList"></div>
                <div id="managerError" role="alert"></div>
            </dialog>
            <dialog id="sessionSheet" class="sheet">
                <div class="eyebrow">
                    "SUPERCODE"
                </div>
                <h2 id="sessionHeading">
                </h2>
                <label>
                    "Session name"
                    <input id="sessionName" maxlength="80" autocomplete="off"/>
                </label>
                <label>
                    "Base folder"
                    <textarea id="baseFolder" rows="3" required=true autocapitalize="none" spellcheck="false" autocomplete="off">
                    </textarea>
                </label>
                <div class="folderNav">
                    <button id="folderHome">
                        "~"
                    </button>
                    <button id="folderParent">
                        "↑"
                    </button>
                    <button id="browseBase">
                        "Browse"
                    </button>
                </div>
                <div id="folders">
                </div>
                <p id="folderError" role="alert">
                </p>
                <div class="row">
                    <button id="cancelSession">
                        "Cancel"
                    </button>
                    <button id="confirmSession" class="primary">
                        "Save"
                    </button>
                </div>
            </dialog>
            <div id="team" hidden=true>
            </div>
            <div id="log" aria-live="polite">
            </div>
            <div class="composer">
                <div id="workerControls"></div>
                <section id="codingQuestion" class="agentChoice" role="group" hidden=true></section>
                <section id="bashApproval" hidden=true>
                    <strong id="approvalTitle">"Run this Bash command?"</strong>
                    <pre id="approvalCommand"></pre>
                    <button id="denyBash">"Decline and pause"</button>
                    <button id="allowBash" class="primary">"Allow once"</button>
                </section>
                <div id="taskProgress" role="progressbar" aria-label="Supercode is working"></div>
                <div id="taskControls">
                    <span id="taskStatus" role="status">"Starting…"</span>
                    <button id="steerTask" title="Send the typed instruction at the next step">"Update task"</button>
                    <button id="cancelTask" title="Cancel current task (Ctrl+C or Ctrl+Z)">"Cancel"</button>
                </div>
                <div id="attachments">
                </div>
                <input hidden=true type="file" id="files" accept="image/png,image/jpeg,image/webp" multiple=true/>
                <textarea id="input" rows="2" aria-label="Task or command" placeholder="Describe a task or type ! for Bash">
                </textarea>
                <div class="row">
                    <button id="capture">
                        "Capture server"
                    </button>
                    <button id="attach" aria-label="Attach images">
                        "＋ Image"
                    </button>
                    <span id="hint">
                        "Paste an image · Shift + Enter for a new line"
                    </span>
                    <div class="promptActions">
                        <button type="button" id="clearPrompt" title="Clear prompt text" aria-label="Clear prompt text">
                            "CLEAR"
                        </button>
                        <button id="send" class="primary">
                            "Send ↑"
                        </button>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
fn Dashboard() -> impl IntoView {
    view! {
        <section id="dashboard" class="page" hidden=move || !selected("overview")>
            <div class="skyline">
                <canvas id="flux" aria-hidden="true"></canvas>
                <div class="eyebrow">"PROJECT ACTIVITY"</div>
                <h1>"Dashboard"</h1>
                <div class="row">
                    <button id="dashboardShell">"Vibe Shell ↗"</button>
                    <button id="reloadStats">"Refresh"</button>
                    <span id="batchSummary" hidden=true></span>
                </div>
            </div>
            <div class="aiUsage">
                <section class="panel">
                    <div class="eyebrow">"Local AI · Current folder"</div>
                    <span class="usageRing" id="localShare" hidden=true></span>
                    <strong id="localTokens">"…"</strong>
                    <div id="localBreakdown"></div>
                    <div id="localCost"></div>
                </section>
                <section class="panel">
                    <div class="eyebrow">"Cloud AI · Current folder"</div>
                    <span class="usageRing" id="cloudShare" hidden=true></span>
                    <strong id="cloudTokens">"…"</strong>
                    <div id="cloudBreakdown"></div>
                    <div id="cloudCost"></div>
                </section>
            </div>
            <div class="small" id="usageUnknown"></div>
            <section class="panel" id="taskUsage" aria-live="polite">
                <div class="eyebrow">"LATEST TASK · SELECTED SESSION"</div>
                <strong id="taskTokens">"No token usage reported"</strong>
                <div id="taskBreakdown"></div>
                <div id="taskCost"></div>
            </section>
            <div id="metrics">
            </div>
            <div class="panels">
                <div class="panel">
                    <h3>
                        "Records by type"
                    </h3>
                    <div id="distribution">
                    </div>
                </div>
                <div class="panel">
                    <h3>
                        "Recent sessions"
                    </h3>
                    <div id="recent">
                    </div>
                </div>
            </div>
            <div class="row">
                <h3>
                    "Latest records"
                </h3>
                <button id="allRecords">
                    "Browse all →"
                </button>
            </div>
            <div class="results" id="latest">
            </div>
        </section>
    }
}

#[component]
fn Library() -> impl IntoView {
    view! {
        <section id="browser" class="page" hidden=move || !selected("records")>
            <div class="eyebrow">
                "PROJECT STORAGE"
            </div>
            <div class="row">
                <h1>
                    "Library"
                </h1>
                <button id="addFile" class="primary">
                    "＋ File"
                </button>
            </div>
            <div id="scopes">
                <button id="here" class="active">
                    "This project"
                </button>
                <button id="everywhere">
                    "All projects"
                </button>
            </div>
            <div id="filters">
                <input id="query" type="search" placeholder="Search text, commands, captions…" aria-label="Search saved records"/>
                <select id="kind" aria-label="Record type">
                    <option value="">
                        "All types"
                    </option>
                </select>
                <input type="number" min="1" id="sessionId" aria-label="Session ID" placeholder="Session #"/>
                <button id="resetQuery">
                    "Reset"
                </button>
            </div>
            <div class="row">
                <span class="meta" id="range" aria-live="polite">
                </span>
                <span class="pager">
                    <button id="prev" aria-label="Previous page">
                        "←"
                    </button>
                    <button id="next" aria-label="Next page">
                        "→"
                    </button>
                </span>
            </div>
            <div id="hits" class="results">
            </div>
        </section>
        <dialog id="inspect">
            <div class="row">
                <strong id="detailTitle">
                </strong>
                <button id="closeDetail">
                    "Close"
                </button>
            </div>
            <p class="meta" id="detailMeta">
            </p>
            <div id="detailBody">
            </div>
            <label>
                "Hashtags"
                <input id="tags" placeholder="#rust #design"/>
            </label>
            <button id="tagRecord">
                "Save tags"
            </button>
            <div class="row">
                <button id="sessionLink">
                    "View session"
                </button>
                <button id="download" class="primary">
                    "Download"
                </button>
            </div>
        </dialog>
        <dialog id="upload">
            <h2>
                "Save a file"
            </h2>
            <div id="uploadError" role="alert">
            </div>
            <p>
                "Indexed in this project’s library. The agent can search it. Keep secrets out."
            </p>
            <label>
                "File · up to 8 MiB"
                <input type="file" id="asset"/>
            </label>
            <label>
                "Searchable caption"
                <textarea rows="3" id="caption" placeholder="Describe the image or file">
                </textarea>
            </label>
            <div class="row">
                <button id="cancelUpload">
                    "Cancel"
                </button>
                <button class="primary" id="saveFile">
                    "Save file"
                </button>
            </div>
        </dialog>
    }
}

#[component]
fn Album() -> impl IntoView {
    view! {
        <section class="page" id="gallery" hidden=move || !selected("album")>
            <div class="row">
                <h1>
                    "Album"
                </h1>
                <button id="addAsset" class="primary">
                    "＋ File"
                </button>
            </div>
            <input id="assetFiles" type="file" multiple=true hidden=true/>
            <input id="albumSearch" type="search" placeholder="File name, #tag or book text"/>
            <input id="assetTags" placeholder="#tags" maxlength="2048"/>
            <progress id="mediaProgress" hidden=true>
            </progress>
            <p id="albumStatus" role="status">
            </p>
            <div id="tiles">
            </div>
            <button id="moreAssets" hidden=true>
                "More"
            </button>
            <dialog id="assetSheet" class="sheet">
                <div class="row">
                    <strong id="assetTitle">
                    </strong>
                    <button id="closeAsset">
                        "×"
                    </button>
                </div>
                <div id="assetView">
                </div>
                <input id="editTags" maxlength="2048" placeholder="#tags"/>
                <div class="row">
                    <a id="assetDownload">
                        "Download"
                    </a>
                    <button id="saveTags" class="primary">
                        "Save"
                    </button>
                </div>
            </dialog>
        </section>
    }
}

#[component]
fn Events() -> impl IntoView {
    let query = RwSignal::new(String::new());
    let filter = RwSignal::new(String::new());
    view! {
        <section class="page" id="events" hidden=move || !selected("logs")>
            <div class="row">
                <h1>
                    "Logs"
                </h1>
                <button id="reloadLogs">
                    "Refresh"
                </button>
            </div>
            <div class="row">
                <input id="logQuery" on:input=move |ev| query.set(event_target_value(&ev).trim().to_lowercase()) placeholder="Filter events"/>
                <select id="logFilter" on:change=move |ev| filter.set(event_target_value(&ev))>
                    <option value="">
                        "All"
                    </option>
                    <option value="ok">
                        "Success"
                    </option>
                    <option value="fail">
                        "Errors"
                    </option>
                </select>
            </div>
            <div id="eventRows">
                {move || {
                    let q=query.get();
                    let status=filter.get();
                    EVENTS.with(|rows|rows.get()).into_iter()
                        .filter(move |r|r.event.contains(&q) && (status.is_empty() || r.ok==(status=="ok")))
                        .map(|r| {
                            let time=js_sys::Date::new(&r.time.into()).to_locale_string("default",&wasm_bindgen::JsValue::UNDEFINED).as_string();
                            view! {
                                <div class="event" class:ok=r.ok class:fail=!r.ok>
                                    <span>{time}</span><span>{r.event}</span>
                                    <span>{r.status}</span><span>{format!("{} ms",r.ms)}</span>
                                </div>
                            }
                        }).collect_view()
                }}
            </div>
        </section>
    }
}

#[component]
fn Fonts() -> impl IntoView {
    view! {
        <dialog id="webSheet" class="sheet typeSheet">
            <form method="dialog">
                <div class="row">
                    <h2>
                        "Web font"
                    </h2>
                    <button aria-label="Close">
                        "×"
                    </button>
                </div>
            </form>
            <select id="webFont" aria-label="Web font">
                <option value="">
                    "System"
                </option>
            </select>
            <pre id="webSample">
                "Aa 01 Il · 한글 가나다\n日本語 中文 · Česky España\n$ git status --short\n  src/main.rs → ✓"
            </pre>
            <div class="row">
                <input type="range" min="11" max="26" aria-label="Size" id="webSize"/>
                <output id="webPx">
                </output>
                <button id="webSave" class="primary">
                    "Save"
                </button>
            </div>
        </dialog>
    }
}

#[component]
fn Settings() -> impl IntoView {
    view! {
        <section id="settings" class="page" hidden=move || !selected("setup")>
            <div class="row">
                <div class="eyebrow">
                    "SUPERCODE"
                </div>
                <button id="webChoose">
                    "Web font"
                </button>
            </div>
            <h1>
                "Model setup"
            </h1>
            <p>
                "Choose the provider for this server and future sessions."
            </p>
            <label><input type="checkbox" id="askExternal" checked=true/>" Ask before one-command read/write access to an additional folder (Vibe Coding and Vibe Shell)"</label>
            <p>"When off, a folder explicitly named in your request can be used automatically. Other folders still require approval."</p>
            <label><input type="checkbox" id="askBash"/>" Ask before each AI Bash command in new web and desktop tasks"</label>
            <div id="providers">
            </div>
            <div class="configBox">
                <div class="row">
                    <h2 id="providerTitle">
                    </h2>
                    <span class="badge" id="keyStatus">
                    </span>
                </div>
                <div id="keyField">
                    <label for="secret" id="keyName">
                        "API key"
                    </label>
                    <div class="modelChooser">
                        <input id="secret" type="password" maxlength="1024" autocomplete="new-password" spellcheck="false" autocapitalize="none"/>
                        <button id="replaceKey" disabled=true>
                            "Save key only"
                        </button>
                    </div>
                </div>
                <p id="keyHelp" class="small">
                </p>
                <div id="cliSetup" hidden=true>
                    <div class="row">
                        <code id="cliLogin"></code>
                        <button id="checkCli" type="button">"Check login"</button>
                    </div>
                    <p id="cliResult" class="small" role="status"></p>
                </div>
                <div id="localPresets" hidden=true>
                    <fieldset id="advisorSettings">
                        <legend>"Advisor mode"</legend>
                        <label><input type="checkbox" id="advisorEnabled"/>" Enable cloud advice when Ollama stalls"</label>
                        <label for="advisorProvider">"Cloud advisor"</label>
                        <select id="advisorProvider">
                            <option value="openai">"OpenAI"</option>
                            <option value="claude">"Claude"</option>
                            <option value="gemini">"Gemini"</option>
                            <option value="grok">"Grok"</option>
                            <option value="codex-cli">"Codex CLI"</option>
                            <option value="claude-cli">"Claude Code CLI"</option>
                            <option value="grok-cli">"Grok CLI"</option>
                        </select>
                        <label id="advisorModelField" hidden=true>"Advisor model"
                            <input id="advisorModel" maxlength="160" autocomplete="off" spellcheck="false"/>
                        </label>
                        <select id="advisorModels" hidden=true aria-label="Available advisor models"></select>
                        <p id="advisorHint" class="small"></p>
                        <p class="small">"After repeated failures, all Vibe Shell nodes share one consultation per Master request. Automatic advice sends only predefined stack and error labels using the selected account or saved key. In local coding, /advisor TASK sends your task text. Omit secrets."</p>
                    </fieldset>
                    <label for="localPreset">"Ollama presets"</label>
                    <select id="localPreset">
                        <option value="">"Choose a local model"</option>
                        <option value="muse-glimmer-1.5:30b">"muse-glimmer-1.5:30b"</option>
                        <option value="inkling-2-mini:26b-a5b-nvfp4">"inkling-2-mini:26b-a5b-nvfp4"</option>
                        <option value="qwen3:1.7b">"qwen3:1.7b"</option>
                    </select>
                </div>
                <label for="model">
                    "Model ID"
                </label>
                <div class="modelChooser">
                    <input id="model" maxlength="160" spellcheck="false" autocapitalize="none"/>
                    <button id="loadModels" aria-controls="models" aria-expanded="false">
                        "Load models"
                    </button>
                </div>
                <select id="models" hidden=true size="5" aria-label="Available models">
                </select>
                <p id="modelResult" role="status" class="small">
                </p>
                <p id="keySaved" class="small" role="status" hidden=true>
                    "API key updated"
                </p>
                <div class="row">
                    <span role="status" id="saved">
                    </span>
                    <button id="apply" class="primary">
                        "Save & activate"
                    </button>
                </div>
            </div>
            <p class="small">
                "Switching providers resumes the last session for that provider. Previous sessions stay in their provider’s database. Keys are stored in ~/.supercode/settings.jsonl on this host and can be read by unrestricted Bash."
            </p>
        </section>
    }
}

#[component]
fn Ssh() -> impl IntoView {
    view! {
        <section id="ssh" class="page" hidden=move || !(selected("shell") || selected("vibeShell"))>
            <div class="row sshTitle">
                <div>
                    <div class="eyebrow">
                        "REMOTE TERMINAL"
                    </div>
                    <h1>
                        "SSH"
                    </h1>
                </div>
                <button id="vibeOpen">"⚡ Vibe Shell"</button>
                <button id="addHost" class="primary">
                    "＋ Connection"
                </button>
            </div>
            <section id="vibe" hidden=true aria-label="Vibe Shell">
                <div class="vibeBar">
                    <strong>"⚡ VIBE SHELL"</strong>
                    <span id="vibeCount"></span>
                    <button id="vibeMode" type="button" popovertarget="vibeModeInfo">
                        <span class="vsSignal" aria-hidden="true"></span>
                        <span id="vibeModeLabel"></span>
                    </button>
                    <div id="vibeModeInfo" popover="auto"></div>
                    <button id="vibeAll" hidden=true>"All"</button>
                    <button id="vibeQuick" title="Run MPSC, quicksort, sliding window and binary tree insertion and inversion in Rust on nodes 1–4">"⚡ QUICK START"</button>
                    <button id="vibeHome">"Default folders"</button>
                    <button id="vibeAdd">"＋ Add Session"</button>
                    <div class="vsTests">
                    <span>"Test"</span>
                    <button id="vibeTwo" aria-pressed="false">"2×2"</button>
                    <button id="vibeThree" aria-pressed="false">"3×3"</button>
                    </div>
                    <button id="vibeStop" hidden=true>"Stop all"</button>
                    <button id="vibeDirection" aria-pressed="false">"↔ Horizontal"</button>
                    <button id="vibeArrange">"Arrange"</button>
                    <button id="vibeClear" title="Erase Master and terminal history">"CLEAR"</button>
                    <button id="vibeCloseAll">"Close all SSH sessions"</button>
                    <button id="vibeExit">"Back to SSH"</button>
                </div>
                <section id="vibeQuestion" class="agentChoice" role="group" hidden=true></section>
                <div id="vibeView" tabindex="0" aria-label="SSH sessions">
                    <div class="vsMaster">
                        <button id="vibeMasterZoom" type="button">"⚡ MASTER"</button>
                        <button id="vibeMasterClear" class="vsErase" type="button"></button>
                        <div id="vibeHistory" role="log" aria-label="Master history" hidden=true></div>
                        <textarea id="vibeGoal" aria-label="Master prompt" maxlength="8192"></textarea>
                        <div class="row">
                            <select id="vibeNotice" aria-label="Assign to"></select>
                            <button id="vibeRun" class="primary">"Run ↑"</button>
                        </div>
                    </div>
                </div>
                <div class="vibeBar">
                    <span id="vibeStatus" role="status"></span>
                    <span id="vibeUsage" hidden=true></span>
                    <div id="workerStrip" hidden=true></div>
                    <button id="vibeMinus" aria-label="Zoom out">"−"</button>
                    <output id="vibeScale"></output>
                    <button id="vibePlus" aria-label="Zoom in">"＋"</button>
                    <button id="vibeFit">"Fit"</button>
                </div>
            </section>
            <dialog id="vibePick" class="sheet" aria-labelledby="vibePickTitle">
                <h2 id="vibePickTitle">"Choose an SSH session"</h2>
                <p id="vibePickInfo" role="status"></p>
                <div id="vibeSources"></div>
                <button id="vibePickCancel">"Cancel"</button>
            </dialog>
            <div class="vaultBar">
                <span id="vaultStatus">
                </span>
                <button id="unlockVault" hidden=true>
                    "Sign in again"
                </button>
            </div>
            <div class="rail" id="favorites">
            </div>
            <div class="dock">
                <div class="rail" id="connections" aria-label="SSH tabs">
                </div>
                <button id="exitSSH" hidden=true>
                    <span aria-hidden="true">
                        "↙"
                    </span>
                    <span>
                        "Exit full screen"
                    </span>
                </button>
                <button id="duplicateTab" title="Duplicate as a new standard SSH session" aria-label="Duplicate SSH session" hidden=true>
                    "⧉ " <span>"Duplicate"</span>
                </button>
                <button id="renameTab" aria-label="Rename SSH session">
                    "•••"
                </button>
                <button id="closeTab" aria-label="Close tab">
                    "×"
                </button>
            </div>
            <div class="row hostBar">
                <span id="connection" role="status">
                    "Disconnected"
                </span>
                <button id="connect">
                    "Connect"
                </button>
            </div>
            <div class="sshLocation" id="sshLocation" hidden=true>
                <button id="remotePath">
                </button>
                <button id="readPath">
                    "pwd"
                </button>
                <button id="returnPath">
                    "cd"
                </button>
            </div>
            <dialog class="sheet" id="remoteSheet">
                <form id="remoteForm">
                    <label>
                        "Remote folder"
                        <input id="remoteFolder" required=true autocapitalize="none" autocomplete="off" spellcheck="false"/>
                    </label>
                    <div class="row">
                        <button id="cancelRemote" type="button">
                            "Cancel"
                        </button>
                        <button class="primary">
                            "Save"
                        </button>
                    </div>
                </form>
            </dialog>
            <div class="sshTools">
                <button id="toggleIME" aria-pressed="false">
                    "IME"
                </button>
                <button id="sshChoose" aria-label="Terminal font">
                    "Aa"
                </button>
                <button id="assist">
                    "✦ AI Assist"
                </button>
                <button id="admin">
                    "Admin"
                </button>
                <button id="jumpEnd" aria-label="Latest output">
                    "↓"
                </button>
                <button id="expand" aria-label="Full screen">
                    "⛶"
                </button>
            </div>
            <dialog id="sshSheet" class="sheet typeSheet">
                <form method="dialog">
                    <div class="row">
                        <h2>
                            "Terminal font"
                        </h2>
                        <button aria-label="Close">
                            "×"
                        </button>
                    </div>
                </form>
                <select id="sshFont" aria-label="Terminal font">
                    <option value="">
                        "System"
                    </option>
                </select>
                <pre id="sshSample">
                    "Aa 01 Il · 한글 가나다\n日本語 中文 · Česky España\n$ git status --short\n  src/main.rs → ✓"
                </pre>
                <div class="row">
                    <input type="range" min="11" max="26" aria-label="Size" id="sshSize"/>
                    <output id="sshPx">
                    </output>
                    <button id="sshSave" class="primary">
                        "Save"
                    </button>
                </div>
            </dialog>
            <dialog class="sheet" id="renameHost">
                <form id="hostNameForm">
                    <label>
                        "Session name"
                        <input id="tabLabel" required=true maxlength="64"/>
                    </label>
                    <div class="row">
                        <button type="button" id="cancelName">
                            "Cancel"
                        </button>
                        <button class="primary">
                            "Save"
                        </button>
                    </div>
                </form>
            </dialog>
            <dialog class="sheet" id="assistSheet">
                <div class="eyebrow" id="assistModel">
                </div>
                <h2>
                    "AI Assist"
                </h2>
                <label>
                    "Question"
                    <textarea rows="2" maxlength="2000" id="question">
                    </textarea>
                </label>
                <label>
                    "Terminal excerpt"
                    <textarea rows="5" maxlength="8000" id="excerpt" spellcheck="false">
                    </textarea>
                </label>
                <button id="includeScreen">
                    "Use visible output"
                </button>
                <p class="small">
                    "Only the text above goes to the model. Remove secrets before sending. No commands will run."
                </p>
                <pre id="advice">
                </pre>
                <div class="row">
                    <button id="closeAssist">
                        "Close"
                    </button>
                    <button class="primary" id="askAssist">
                        "Ask AI"
                    </button>
                </div>
            </dialog>
            <div id="pty">
            </div>
            <div id="imeBar" hidden=true>
                <input id="imeText" autocomplete="off" spellcheck="false" autocorrect="off" autocapitalize="none" placeholder="한글 · 中文 · 日本語"/>
                <button id="imeInsert">
                    "Insert"
                </button>
                <button id="imeEnter">
                    "Enter"
                </button>
            </div>
            <div class="row">
                <div id="softKeys" hidden=true>
                    <button data-key="3">
                        "Ctrl C"
                    </button>
                    <button data-key="9">
                        "Tab"
                    </button>
                    <button data-key="27">
                        "Esc"
                    </button>
                </div>
                <button id="forgetAdmin" hidden=true>
                    "Forget sudo"
                </button>
                <button id="forget" hidden=true>
                    "Forget password"
                </button>
            </div>
            <p class="small">
                "Only excerpts you submit to AI Assist are sent to the model. Disconnect when finished."
            </p>
            <dialog id="hostSheet" class="sheet">
                <div class="eyebrow">
                    "SSH"
                </div>
                <h2>
                    "New connection"
                </h2>
                <label>
                    "Name"
                    <input id="hostLabel" maxlength="64" placeholder="Production" autocomplete="off"/>
                </label>
                <label>
                    "Host"
                    <input id="host" placeholder="host.example.com" autocomplete="off" autocapitalize="none" spellcheck="false"/>
                </label>
                <div class="hostFields">
                    <label>
                        "User"
                        <input id="sshUser" placeholder="dev" autocomplete="off" autocapitalize="none" spellcheck="false"/>
                    </label>
                    <label>
                        "Port"
                        <input id="port" value="22" type="number" min="1" max="65535"/>
                    </label>
                </div>
                <label class="toggle">
                    <input type="checkbox" id="starHost"/>
                    "Save to favorites"
                </label>
                <p class="small">
                    {if window().location().protocol().as_deref() == Ok("http:") {
                        "Favorites are saved on this Mac. SSH passwords are not saved."
                    } else {
                        "Favorites sync to your wallet. Saving passwords is optional."
                    }}
                </p>
                <div class="row">
                    <button id="cancelHost">
                        "Cancel"
                    </button>
                    <button class="primary" id="openHost">
                        "Connect"
                    </button>
                </div>
            </dialog>
            <dialog id="sshPrompt" class="sheet">
                <div class="eyebrow">
                    "OPENSSH"
                </div>
                <h2 id="sshIdentity">
                </h2>
                <pre id="challengeText">
                </pre>
                <p id="verifyHost">
                    "Verify the fingerprint with the host owner before accepting."
                </p>
                <div id="secretEntry">
                    <input id="sshSecret" type="password" autocomplete="off" autocapitalize="none" spellcheck="false" maxlength="4096" aria-label="SSH password"/>
                    <label class="toggle" id="rememberRow">
                        <input type="checkbox" id="rememberSSH"/>
                        "Save to encrypted wallet vault"
                    </label>
                </div>
                <label id="migrationRow" class="toggle" hidden=true>
                    <input type="checkbox" id="migrateSSH"/>
                    "Sync this browser password to my vault"
                </label>
                <button id="loginForSudo" hidden=true>
                    "Use SSH password for sudo"
                </button>
                <button id="differentSecret" hidden=true>
                    "Use a different password"
                </button>
                <p role="alert" class="small" id="promptWarning">
                </p>
                <div class="row">
                    <button id="dismissPrompt">
                        "Cancel"
                    </button>
                    <button class="primary" id="approvePrompt">
                        "Continue"
                    </button>
                </div>
            </dialog>
        </section>
    }
}

#[component]
fn Notes() -> impl IntoView {
    view! {
        <section id="notebook" hidden=move || !selected("notes")>
            <div class="eyebrow">
                "PROJECT MEMORY"
            </div>
            <h2>
                "Project notes"
            </h2>
            <p>
                "Saved in SQLite for this project. Notes are shared with the model. Keep secrets out."
            </p>
            <input id="noteSearch" type="search" placeholder="Search notes or #tags"/>
            <div id="list">
            </div>
            <label>
                "Title"
                <input id="name" maxlength="200" placeholder="Architecture, decisions, next steps…"/>
            </label>
            <label>
                "Hashtags"
                <input id="noteTags" maxlength="2048" placeholder="#project #ideas" autocomplete="off"/>
            </label>
            <label>
                "Contents"
                <textarea id="body" rows="10" placeholder="Add notes, code, logs or JSON">
                </textarea>
            </label>
            <div class="row">
                <button id="remove">
                    "Delete"
                </button>
                <button id="save" class="primary">
                    "Save note"
                </button>
            </div>
        </section>
    }
}

#[component]
pub fn Console() -> impl IntoView {
    // Allocate shared signals on the root owner, outside reactive children.
    crate::PAGE.with(|_| ());
    SESSIONS.with(|_| ());
    EVENTS.with(|_| ());
    view! {
        <Header/>
        <Login/>
        <Capture/>
        <main id="desk" hidden>
            <Sidebar/>
            <Chat/>
            <Dashboard/>
            <Library/>
            <Album/>
            <Events/>
            <Fonts/>
            <Settings/>
            <Ssh/>
            <Notes/>
            <dialog id="vibeConfirm" aria-labelledby="vibeConfirmTitle" aria-describedby="vibeConfirmText">
                <div class="vsScope"></div>
                <h2 id="vibeConfirmTitle"></h2>
                <p id="vibeConfirmText"></p>
                <div class="vsKept"></div>
                <div class="vsActions">
                    <button id="vibeCancelClear" type="button"></button>
                    <button id="vibeConfirmClear" type="button"></button>
                </div>
            </dialog>
        </main>
        <div id="alert" role="alert" hidden></div>
    }
}
