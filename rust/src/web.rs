use crate::library::Library;
use crate::{auth::Auth, remote::Shared};
use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
#[derive(Clone)]
struct App {
    agent: Shared,
    library: Arc<Mutex<Library>>,
    auth: Arc<Mutex<Auth>>,
    origins: Vec<String>,
    desktop: Option<String>,
}

pub fn router(
    agent: Shared,
    origins: Vec<String>,
    library: Library,
    auth: Auth,
    desktop: Option<String>,
) -> Result<Router> {
    let app = App {
        agent,
        library: Arc::new(Mutex::new(library)),
        auth: Arc::new(Mutex::new(auth)),
        origins,
        desktop: desktop.clone(),
    };
    let entry = desktop
        .as_ref()
        .map_or("/".to_owned(), |p| format!("{p}/index.html"));
    let assets = Router::new()
        .route(
            &entry,
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/manifest.webmanifest",
            get(|| async {
                (
                    [("content-type", "application/manifest+json")],
                    include_bytes!("../web/manifest.webmanifest").as_slice(),
                )
            }),
        )
        .route(
            "/sw.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_bytes!("../web/sw.js").as_slice(),
                )
            }),
        )
        .route(
            "/icon.svg",
            get(|| async {
                (
                    [("content-type", "image/svg+xml")],
                    include_bytes!("../web/icon.svg").as_slice(),
                )
            }),
        )
        .route(
            "/faces.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_bytes!("../web/faces.css").as_slice(),
                )
            }),
        )
        .route(
            "/icon-180.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/icon-180.png").as_slice(),
                )
            }),
        )
        .route(
            "/icon-192.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/icon-192.png").as_slice(),
                )
            }),
        )
        .route(
            "/icon-512.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/icon-512.png").as_slice(),
                )
            }),
        )
        .route(
            "/maskable.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/maskable.png").as_slice(),
                )
            }),
        )
        .route(
            "/fonts/{name}",
            get(
                |axum::extract::Path(name): axum::extract::Path<String>| async move {
                    match include!(concat!(env!("OUT_DIR"), "/fonts.rs")) {
                        Some((mime, bytes)) => ([("content-type", mime)], bytes).into_response(),
                        None => StatusCode::NOT_FOUND.into_response(),
                    }
                },
            ),
        )
        .route(
            "/flux.png",
            get(|| async {
                (
                    [
                        ("content-type", "image/png"),
                        ("cache-control", "private, max-age=86400"),
                    ],
                    include_bytes!("../web/flux.png").as_slice(),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/style.css"),
                )
            }),
        )
        .route(
            "/library.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/library.js"),
                )
            }),
        )
        .route(
            "/activity-file.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/activity-file.png").as_slice(),
                )
            }),
        )
        .route(
            "/activity-folder.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/activity-folder.png").as_slice(),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/signer.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/signer.bundle.js"),
                )
            }),
        )
        .route(
            "/terminal.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/terminal.bundle.js"),
                )
            }),
        )
        .route(
            "/terminal.css",
            get(|| async {
                (
                    [("content-type", "text/css")],
                    include_str!("../web/terminal.bundle.css"),
                )
            }),
        )
        .route(
            "/harbour.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/harbour.png").as_slice(),
                )
            }),
        )
        .route(
            "/bot.png",
            get(|| async {
                (
                    [("content-type", "image/png")],
                    include_bytes!("../web/bot.png").as_slice(),
                )
            }),
        )
        .route(
            "/ui.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/ui.bundle.js"),
                )
            }),
        )
        .route(
            "/sparks.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/sparks.bundle.js"),
                )
            }),
        );
    let assets = assets
        .route(
            "/boot.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../web/boot.js"),
                )
            }),
        )
        .route(
            "/console.js",
            get(|| async {
                (
                    [("content-type", "text/javascript")],
                    include_str!("../frontend/dist/console.js"),
                )
            }),
        )
        .route(
            "/console_bg.wasm",
            get(|| async {
                (
                    [("content-type", "application/wasm")],
                    include_bytes!("../frontend/dist/console_bg.wasm").as_slice(),
                )
            }),
        );
    let endpoints = Router::new()
        .route("/album", post(upload_asset))
        .route("/album/{id}", get(download_asset))
        .route("/ssh", get(ssh))
        .route("/api", post(api));
    let routes = match desktop {
        Some(prefix) => assets.nest(&prefix, endpoints),
        None => assets.merge(endpoints),
    };
    Ok(routes.layer(DefaultBodyLimit::max(12*1024*1024))
        .layer(axum::middleware::map_response(|mut r:Response|async move{
            let h=r.headers_mut();
            h.insert("cache-control","no-store".parse().unwrap());
            h.insert("x-content-type-options","nosniff".parse().unwrap());
            h.insert("content-security-policy","default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; connect-src 'self'; font-src 'self'; media-src 'self'; manifest-src 'self'; worker-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'".parse().unwrap());
            r
        })).with_state(app))
}
async fn api(State(app): State<App>, headers: HeaderMap, Json(v): Json<Value>) -> Response {
    if matches!(
        v["action"].as_str(),
        Some("logs" | "progress" | "progress-stream" | "run-result")
    ) {
        return handle(app, headers, v).await;
    }
    let mut event =
        crate::audit::Event::start(crate::audit::action(v["action"].as_str().unwrap_or("")));
    let response = handle(app, headers, v).await;
    event.status(response.status().as_u16().into());
    response
}
async fn handle(app: App, headers: HeaderMap, v: Value) -> Response {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !app.origins.iter().any(|allowed| allowed == origin) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = app.session_token(&headers);
    let action = v["action"].as_str().unwrap_or("");
    {
        let mut auth = app.auth.lock().unwrap();
        if app.desktop.is_some() && matches!(action, "challenge" | "login" | "logout") {
            return StatusCode::NOT_FOUND.into_response();
        }
        match action {
            "challenge" => return Json(auth.challenge(origin)).into_response(),
            "login"
                if !v["challenge"].as_str().is_some_and(|message| {
                    message.lines().nth(1) == Some(&format!("Authorize Bash access at {origin}"))
                }) =>
            {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            "login" => {
                return match auth.login(v.clone()) {
                    Ok(id) => (
                        [("set-cookie", app.session_cookie(&id, 3600))],
                        Json(json!({})),
                    )
                        .into_response(),
                    Err(_) => StatusCode::UNAUTHORIZED.into_response(),
                };
            }
            "logout" => {
                auth.logout(token);
                return ([("set-cookie", app.session_cookie("", 0))], Json(json!({})))
                    .into_response();
            }
            _ if !auth.valid(token) => return StatusCode::UNAUTHORIZED.into_response(),
            _ => {}
        }
    }
    if action == "progress-stream" {
        let run = if let Some(group) = v["batch"].as_str() {
            app.auth
                .lock()
                .unwrap()
                .workspace()
                .ok()
                .flatten()
                .and_then(|owner| crate::vibe::live(owner, group))
        } else {
            let mut hub = app.agent.lock().await;
            let Some(id) = v["session"].as_i64() else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            if !hub.attached() || v["provider"] != hub.provider.name() || hub.get(id).is_err() {
                return StatusCode::NOT_FOUND.into_response();
            }
            hub.runs.get(&id).and_then(|r| r.upgrade())
        };
        return match run {
            Some(run) => crate::live::response(&run, app.auth.clone(), token.to_owned()),
            None => StatusCode::NO_CONTENT.into_response(),
        };
    }
    if matches!(
        action,
        "vault-list" | "vault-read" | "vault-write" | "vault-delete"
    ) {
        let owner = app.auth.lock().unwrap().workspace();
        return match tokio::task::spawn_blocking(move || owner?.context("no owner")?.vault(&v))
            .await
        {
            Ok(result) => respond(result),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    if matches!(action, "album" | "album-tag") {
        let owner = app.auth.lock().unwrap().workspace();
        return match tokio::task::spawn_blocking(move || {
            crate::album::list(owner?.context("owner")?, &v)
        })
        .await
        {
            Ok(result) => respond(result),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    if matches!(action, "capture" | "logs") {
        let task = if action == "capture" {
            crate::images::capture
        } else {
            crate::audit::recent
        };
        return match tokio::task::spawn_blocking(task).await {
            Ok(result) => respond(result),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    if matches!(
        action,
        "vibe-approve"
            | "vibe-answer"
            | "vibe-status"
            | "vibe-start"
            | "vibe-stop"
            | "vibe-clear"
            | "vibe-clear-node"
            | "vibe-revise"
            | "vibe-clear-master"
    ) {
        let owner = app.auth.lock().unwrap().workspace();
        let provider = if action == "vibe-start" {
            Some(app.agent.lock().await.provider)
        } else {
            None
        };
        return respond(owner.and_then(|w| {
            crate::vibe::handle_with_provider(w.context("no owner")?, &v, provider)
        }));
    }
    if action == "disconnect" {
        if let Some(id) = v["id"].as_str() {
            crate::ssh::stop(id)
        }
        return Json(json!({})).into_response();
    }
    if matches!(
        action,
        "tab-folder"
            | "ssh-view"
            | "rename-tab"
            | "favorite"
            | "favorites"
            | "unfavorite"
            | "tabs"
            | "grid-tabs"
            | "duplicate-tab"
            | "open-tab"
            | "select-tab"
            | "close-tab"
    ) {
        let result = app
            .auth
            .lock()
            .unwrap()
            .workspace()
            .and_then(|w| w.context("no owner")?.ssh(&v))
            .map(|mut data| {
                if action == "close-tab" {
                    crate::ssh::stop(v["id"].as_str().unwrap_or(""))
                }
                if action == "tabs"
                    && let Some(rows) = data["rows"].as_array_mut()
                {
                    for row in rows {
                        row["live"] = json!(crate::ssh::live(row["id"].as_str().unwrap_or("")))
                    }
                }
                data
            });
        return respond(result);
    }
    if matches!(action, "preferences" | "appearance") {
        return match crate::settings::preferences(&v) {
            Ok(data) => Json(data).into_response(),
            Err(_) => StatusCode::BAD_REQUEST.into_response(),
        };
    }
    if matches!(action, "models" | "cli-status") {
        let result = async {
            let provider = crate::Provider::parse(v["provider"].as_str().context("provider")?)?;
            if action == "cli-status" {
                provider.check_login().await?;
                return Ok(json!({"signedIn":true}));
            }
            provider.models(v["key"].as_str().unwrap_or("")).await
        }
        .await;
        return respond(result);
    }
    if action == "ssh-assist" {
        let p = app.agent.lock().await.provider;
        let run = crate::activity::Activity::new(false);
        let result = run.clone().scope(crate::Api::assist(p, &v)).await;
        return respond(result.map(|mut data| {
            data["usage"] = json!(run.usage());
            data
        }));
    }
    if matches!(
        action,
        "dashboard" | "tag" | "search" | "record" | "upload" | "save" | "delete"
    ) {
        let base = {
            let hub = app.agent.lock().await;
            match hub.base(v["consoleId"].as_i64().unwrap_or(hub.active)) {
                Ok(base) => base,
                Err(e) => return respond(Err(e)),
            }
        };
        let result = tokio::task::spawn_blocking(move || {
            if v["all"] == true {
                match v["action"].as_str() {
                    Some("search") => {
                        return crate::library::worldwide(
                            v["q"].as_str().unwrap_or(""),
                            v["kind"].as_str().unwrap_or(""),
                            v["session"].as_i64(),
                            v["offset"].as_u64().unwrap_or(0).try_into()?,
                            v["limit"].as_u64().unwrap_or(20).try_into()?,
                        );
                    }
                    Some("record" | "tag") => {
                        let p = crate::Provider::parse(
                            v["provider"].as_str().context("missing provider")?,
                        )?;
                        return records(&Library::open(&crate::directory(p)?, "")?, &v);
                    }
                    _ => anyhow::bail!("invalid library action"),
                }
            }
            let mut db = app
                .library
                .lock()
                .map_err(|_| anyhow::anyhow!("library unavailable"))?;
            db.cwd = base;
            records(&db, &v)
        })
        .await;
        return match result {
            Ok(Ok(value)) => Json(value).into_response(),
            Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
    }
    let result: Result<Value> = async {
        // Host authentication can take seconds. Do not block other sessions.
        if action == "configure" {
            let p = crate::Provider::parse(v["provider"].as_str().context("missing provider")?)?;
            if p.cli().is_some() {
                p.check_login().await?;
            }
        }
        let mut hub = app.agent.lock().await;
        if !hub.attached() {
            let owner = app.auth.lock().unwrap().workspace()?.context("no owner")?;
            hub.attach(owner)?;
        }
        if action == "settings" {
            return Ok(hub.provider.settings());
        }
        if action == "replace-key" {
            let p = crate::Provider::parse(v["provider"].as_str().context("missing provider")?)?;
            p.replace_key(v["key"].as_str().context("missing key")?)?;
            return Ok(hub.provider.settings());
        }
        if action == "configure" {
            let p = crate::Provider::parse(v["provider"].as_str().context("missing provider")?)?;
            let library = crate::library(p)?;
            hub.configure(p, &v)?;
            *app.library.lock().unwrap() = library;
            return Ok(p.settings());
        }
        anyhow::ensure!(
            v["provider"]
                .as_str()
                .is_none_or(|name| name == hub.provider.name()),
            "Provider changed. Refresh before sending."
        );
        if action == "revise-context" {
            return hub.revise_context(&v);
        }
        if action == "clear-session" {
            let id = v["session"].as_i64().context("missing session")?;
            anyhow::ensure!(v["provider"] == hub.provider.name(), "Missing or changed provider");
            hub.clear_history(id)?;
            return Ok(json!({"ok":true}));
        }
        if action == "master" {
            return hub.master();
        }
        if action == "session-manager" {
            return hub.session_manager();
        }
        if matches!(action,"archive-session"|"restore-session") {
            anyhow::ensure!(v["provider"] == hub.provider.name(),"Missing or changed provider");
            return hub.manage_archive(v["id"].as_i64().context("session id")?,action=="archive-session");
        }
        if action == "sessions" {
            return hub.snapshot();
        }
        if matches!(action, "new-session" | "switch-session" | "rename-session") {
            let id = if action == "new-session" {
                None
            } else {
                Some(v["id"].as_i64().context("session id")?)
            };
            return hub.choose(id, v["title"].as_str(), v["base"].as_str());
        }
        if action == "run-result" {
            use tokio::sync::oneshot::error::TryRecvError;
            let id = v["session"].as_i64().context("Missing session")?;
            let request = uuid::Uuid::parse_str(v["requestId"].as_str().context("Missing request")?)?;
            anyhow::ensure!(hub.web_requests.get(&id)==Some(&request), "Task changed. Refresh this session.");
            let response = hub.web_results.get_mut(&id).context("Refresh to see the saved session.")?.try_recv();
            if matches!(response, Err(TryRecvError::Empty)) {
                return Ok(json!({"pending":true}));
            }
            hub.web_results.remove(&id);
            return response.context("Task interrupted. Refresh to see saved progress.")?;
        }
        if action == "server-status" {
            anyhow::ensure!(v["provider"]==hub.provider.name(),"Provider changed");
            let live=hub.get(v["session"].as_i64().context("session id")?)?;
            drop(hub);
            let Ok(mut agent)=live.try_lock_owned() else {return Ok(json!({"busy":true}))};
            let session=&mut agent.session;
            return Ok(json!({"server":session.server.snapshot(&session.library.cwd)?}));
        }
        if action == "session-usage" {
            let id = v["session"].as_i64().context("session id")?;
            hub.base(id)?;
            let provider = hub.provider;
            drop(hub);
            return tokio::task::spawn_blocking(move || crate::usage::session(provider,id)).await?;
        }
        if action == "task-usage" {
            let id = v["session"].as_i64().unwrap_or(hub.active);
            let base = hub.base(id)?;
            let sources = hub.usage_sources()?;
            let selected = hub.provider;
            drop(hub);
            return tokio::task::spawn_blocking(move || {
                crate::usage::project(sources, selected, id, base)
            }).await?;
        }
        if matches!(action, "progress" | "cancel") {
            let id = v["session"].as_i64().unwrap_or(hub.active);
            // Validate in this user's hub. Live sessions are already in memory.
            hub.get(id)?;
            let run = hub.runs.get(&id).and_then(|r| r.upgrade());
            drop(hub);
            if action == "cancel"
                && let Some(run) = &run
            {
                run.cancel();
            }
            // An intermediary may buffer the live response. Supply a catch-up snapshot on status reads.
            let coding = run.as_ref().and_then(|r| r.live.borrow().get("coding").cloned());
            return Ok(json!({"coding":coding.as_deref(),"busy":run.is_some(),"label":run.as_ref().map(|r|r.label()),"workers":run.as_ref().map(|r|r.workers()),"question":run.as_ref().and_then(|r|r.questions.as_ref()?.current()),"approval":run.as_ref().and_then(|r|r.approval()),"source":run.as_ref().and_then(|r|r.source.lock().unwrap().clone()),"timeline":run.as_ref().map(|r|r.timeline.lock().unwrap().snapshot())}));
        }
        let mut state = hub.snapshot()?;
        if action == "state" {
            state["desktop"] = json!(app.desktop.is_some());
            use sha3::Digest;
            state["vaultSession"] = json!(alloy_primitives::hex::encode(sha3::Sha3_256::digest(
                token.as_bytes()
            )));
        }
        let id = v["session"].as_i64().unwrap_or(hub.active);
        let base = hub.base(id)?;
        if action == "folders" {
            let path = v["path"].as_str().unwrap_or(".").to_owned();
            drop(hub);
            return tokio::task::spawn_blocking(move || crate::project::folders(&base, &path))
                .await?;
        }
        state["cwd"] = json!(base);
        let live = hub.get(id)?;
        state["active"] = json!(id);
        if action == "run"
            && v["images"].as_array().is_none_or(|a| a.is_empty())
            && let Some(out) = hub.route(v["input"].as_str().unwrap_or(""), id)?
        {
            return Ok(json!({"ok":true,"output":out,"switched":true}));
        }
        if action=="cancel-worker" {
            let run=hub.runs.get(&id).and_then(|r|r.upgrade()).context("Task no longer active")?;
            run.cancel_worker(v["worker"].as_str().context("Missing worker")?)?;
            return Ok(json!({"ok":true}));
        }
        if action=="answer-question" {
            let run=hub.runs.get(&id).and_then(|r|r.upgrade()).context("Task no longer active")?;
            run.questions.as_ref().context("No questions")?.answer(&v)?;
            return Ok(json!({"ok":true}));
        }
        if action=="approve-bash" {
            let run=hub.runs.get(&id).and_then(|r|r.upgrade()).context("Task no longer active")?;
            run.decide(v["approval"].as_str().context("Missing approval")?,v["allow"].as_bool().context("Missing decision")?)?;
            return Ok(json!({"ok":true}));
        }
        if action=="steer" {
            let run=hub.runs.get(&id).and_then(|r|r.upgrade()).context("Task no longer active")?;
            run.inbox.lock().unwrap().as_ref().context("This task is not accepting updates")?.send(v["input"].as_str().context("Missing instruction")?)?;
            return Ok(json!({"ok":true}));
        }
        let guard = live.try_lock_owned();
        let ask = action == "run" && crate::settings::read()?.get("WEB_ASK_BASH").is_some_and(|v|v!=false);
        let run = crate::activity::Activity::web(ask);
        let mut reply = None;
        if action == "run" && guard.is_ok() {
            hub.runs.insert(id, Arc::downgrade(&run));
            // Match a lost HTTP response to this session without replaying the command.
            hub.web_requests.remove(&id);
            hub.web_results.remove(&id);
            if let Some(request) = v["requestId"].as_str().and_then(|s| uuid::Uuid::parse_str(s).ok()) {
                hub.web_requests.insert(id, request);
                if v["background"] == true && v["input"].as_str().is_some_and(|s| !s.trim_start().starts_with(['/', '!']) || s.split_whitespace().next() == Some("/parallel")) {
                    let (tx, rx) = tokio::sync::oneshot::channel();
                    hub.web_results.insert(id, rx);
                    reply = Some(tx);
                }
            }
        }
        if action == "state" {
            state["lastRequest"] = json!(hub.web_requests.get(&id).map(|id| id.simple().to_string()));
        }
        drop(hub);
        match action {
            "state" => {
                if let Ok(mut agent) = guard {
                    let session=&mut agent.session;
                    state["server"]=json!(session.server.snapshot(&session.library.cwd)?);
                    let mut history = agent.history();
                    state["rows"] = history["rows"].take();
                    state["revision"] = history["revision"].take();
                    state["notes"] = json!(agent.session.library.notes()?);
                    state["noteTags"] = json!(agent.session.library.note_tags()?);
                } else {
                    state["busy"] = json!(true);
                    state["rows"] = json!([]);
                    let mut db = app.library.lock().unwrap();
                    db.cwd = base;
                    state["notes"] = json!(db.notes()?);
                    state["noteTags"] = json!(db.note_tags()?);
                }
                Ok(state)
            }
            "run" => {
                let mut agent = guard.context("Session busy")?;
                if let Some(instance)=v["serverInstance"].as_str() {
                    let session=&mut agent.session;
                    let snapshot=session.server.snapshot(&session.library.cwd)?;
                    anyhow::ensure!(snapshot.as_ref().is_some_and(|s|s["instance"]==instance),"Project server changed. Refresh before retrying.");
                }
                let input = v["input"].as_str().context("missing input")?.to_owned();
                let images = crate::images::from_web(&v["images"])?;
                if images.is_empty() && let Some(result)=crate::activity::CURRENT.sync_scope(run.clone(), ||crate::checkpoint::local_for(&agent.session,&input,&agent.provider.model())) {
                    return Ok(json!({"ok":true,"output":result?,"local":true,"timeline":run.timeline.lock().unwrap().snapshot()}));
                }
                let local=images.is_empty() && (crate::mcp::matches(&input) || crate::pty::Server::matches(&input));
                // Accepted work survives a browser disconnect.
                let activity = run.clone();
                let owner = app.auth.lock().unwrap().workspace()?;
                let task = tokio::spawn(async move {
                    let result = run.clone().scope(agent.run(&input, &images)).await;
                    let recordings = match owner {
                        Some(owner) => crate::album::save_recordings(owner,&run).await?,
                        None => Vec::new(),
                    };
                    let (ok,out) = if run.stop.is_cancelled() {
                        (false, "Cancelled".to_owned())
                    } else {
                        result?
                    };
                    Ok::<_,anyhow::Error>(json!({"ok":ok,"output":out,"recordings":recordings,"usage":activity.usage(),"local":local,"timeline":activity.timeline.lock().unwrap().snapshot()}))
                });
                if let Some(reply) = reply {
                    // Return immediately so mobile clients never hold a multi-minute POST.
                    tokio::spawn(async move {
                        let _ = reply.send(task.await.unwrap_or_else(|err| Err(err.into())));
                    });
                    return Ok(json!({"pending":true}));
                }
                task.await?
            }
            _ => anyhow::bail!("unknown action"),
        }
    }
    .await;
    respond(result)
}
fn respond(result: Result<Value>) -> Response {
    match result {
        Ok(data) => Json(data).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

fn records(db: &Library, v: &Value) -> Result<Value> {
    let action = v["action"].as_str().unwrap_or("");
    let field = |k: &str| v[k].as_str().context("missing field");
    match action {
        "dashboard" => db.dashboard(),
        "tag" => db.tag(v["id"].as_i64().context("missing id")?, field("tags")?),
        "search" => db.search(
            v["q"].as_str().unwrap_or(""),
            v["kind"].as_str().unwrap_or(""),
            v["session"].as_i64(),
            v["offset"].as_u64().unwrap_or(0).try_into()?,
            v["limit"].as_u64().unwrap_or(20).try_into()?,
        ),
        "record" => db.record(v["id"].as_i64().context("missing id")?, true),
        "upload" => {
            let id = db.upload(
                field("name")?,
                &STANDARD.decode(field("data")?)?,
                v["caption"].as_str().unwrap_or(""),
            )?;
            Ok(json!({"id":id}))
        }
        "save" | "delete" => {
            if action == "save" {
                db.save_note(field("name")?, field("body")?, v["tags"].as_str())?
            } else {
                db.note(field("name")?, None)?
            }
            Ok(json!({}))
        }
        _ => anyhow::bail!("unknown action"),
    }
}

impl App {
    fn session_cookie(&self, id: &str, age: u32) -> String {
        format!("__Host-sc={id}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age={age}")
    }
    fn session_token<'a>(&'a self, headers: &'a HeaderMap) -> &'a str {
        // Desktop routes are nested under the per-launch capability.
        if let Some(prefix) = &self.desktop {
            return prefix;
        }
        let name = "__Host-sc=";
        headers
            .get("cookie")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(';').find_map(|x| x.trim().strip_prefix(name)))
            .unwrap_or("")
    }
}
async fn ssh(
    State(app): State<App>,
    headers: HeaderMap,
    ws: axum::extract::WebSocketUpgrade,
) -> Response {
    let Some(origin) = headers.get("origin").and_then(|s| s.to_str().ok()) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    if !app.origins.iter().any(|s| s == origin) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = app.session_token(&headers).to_owned();
    if !app.auth.lock().unwrap().valid(&token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    ws.max_message_size(65536)
        .max_frame_size(65536)
        .on_upgrade(move |socket| async move {
            let _ = crate::ssh::bridge(socket, app.auth, token).await;
        })
}

fn album_owner(app: &App, headers: &HeaderMap) -> Option<crate::workspace::Workspace> {
    let auth = app.auth.lock().ok()?;
    if !auth.valid(app.session_token(headers)) {
        return None;
    }
    auth.workspace().ok().flatten()
}
async fn upload_asset(
    State(app): State<App>,
    headers: HeaderMap,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
    body: axum::body::Body,
) -> Response {
    let mut event = crate::audit::Event::start("album-upload");
    if !app
        .origins
        .iter()
        .any(|o| Some(o.as_str()) == headers.get("origin").and_then(|v| v.to_str().ok()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(owner) = album_owner(&app, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let response = respond(
        crate::album::upload(
            owner,
            query.get("name").cloned().unwrap_or_default(),
            query.get("tags").cloned().unwrap_or_default(),
            body,
        )
        .await,
    );
    event.status(response.status().as_u16().into());
    response
}
async fn download_asset(
    State(app): State<App>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Response {
    let mut event = crate::audit::Event::start("album-read");
    let Some(owner) = album_owner(&app, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let response = crate::album::download(owner.dir, id, headers)
        .await
        .unwrap_or_else(|_| StatusCode::NOT_FOUND.into_response());
    event.status(response.status().as_u16().into());
    response
}
