use crate::{
    Api,
    event_capnp::{reply, turn},
    harness,
    images::{self, Images},
    store::Session,
};
use anyhow::{Context, Result, ensure};
use bytes::{Buf, Bytes};
use capnp::{message, serialize_packed as packed};
use rustls::{
    RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::WebPkiClientVerifier,
};
use std::{env, fs, net::SocketAddr, sync::Arc, time::Duration};
use tokio::sync::Mutex;

const MIME: &str = "application/x-capnp-packed";
const PATH: &str = "/v1/turn";
pub type Shared = Arc<Mutex<crate::workspace::Hub>>;
async fn dispatch(state: &Shared, text: &str, images: &Images) -> Result<(bool, String)> {
    let mut hub = state.lock().await;
    let id = hub.active;
    if images.is_empty()
        && let Some(result) = hub.route(text, id)?
    {
        return Ok((true, result));
    }
    let agent = hub.current()?;
    drop(hub);
    let mut guard = agent.lock().await;
    if let Ok(run) = crate::activity::CURRENT.try_with(Arc::downgrade) {
        state.lock().await.runs.insert(id, run);
    }
    guard.run(text, images).await
}
pub struct Agent {
    pub session: Session,
    pub provider: crate::Provider,
    pub api: Option<Api>,
}

impl Agent {
    pub fn history(&self) -> serde_json::Value {
        use serde_json::json;
        // The full transcript stays in SQLite. Keep manual Bash and program output
        // visible, without replaying the agent's intermediate tool traffic.
        let mut internal = std::collections::HashSet::new();
        let rows: Vec<_> = self
            .session
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                let mut row = if item["role"] == "user" {
                    let content = &item["content"];
                    if let Some(parts) = content.as_array() {
                        Some(json!([
                            "user",
                            parts.first()?["text"],
                            parts
                                .iter()
                                .skip(1)
                                .map(|v| &v["image_url"])
                                .collect::<Vec<_>>()
                        ]))
                    } else {
                        Some(json!(["user", content]))
                    }
                } else if item["type"] == "function_call" {
                    let args: serde_json::Value =
                        serde_json::from_str(item["arguments"].as_str()?).ok()?;
                    if let Some(phase) = args["phase"].as_str() {
                        if !matches!(phase, "verify" | "playtest") {
                            internal.insert(item["call_id"].as_str()?);
                        }
                        return None;
                    }
                    Some(json!(["command", args["command"]]))
                } else if item["type"] == "function_call_output" {
                    if internal.contains(item["call_id"].as_str()?) {
                        return None;
                    }
                    Some(json!(["shell", item["output"]]))
                } else if item["type"] == "message" {
                    Some(json!(["agent", item["content"][0]["text"]]))
                } else {
                    None
                }?;
                let fields = row.as_array_mut()?;
                if fields.len() == 2 {
                    fields.push(json!([]));
                }
                fields.push(json!(index));
                Some(row)
            })
            .collect();
        json!({"revision":self.session.revision(),"cwd":self.session.library.cwd,"provider":self.provider.name(),"local":self.provider==crate::Provider::Ollama,"rows":rows})
    }
    pub async fn run(&mut self, input: &str, images: &Images) -> Result<(bool, String)> {
        let input = input.trim();
        ensure!(
            !crate::pty::matches(input),
            "Use /pty as a standalone text command"
        );
        ensure!(
            !input.is_empty() && input.len() <= 32768,
            "invalid prompt length"
        );
        if images.is_empty() && crate::pty::Server::matches(input) {
            return Ok((
                true,
                self.session
                    .server
                    .handle(&self.session.library.cwd, input)
                    .await?,
            ));
        }
        if images.is_empty()
            && let Some(result) = self.session.library.slash(input)
        {
            return Ok((true, result?));
        }
        if images.is_empty()
            && let Some(result) =
                crate::checkpoint::local_for(&self.session, input, &self.provider.model())
        {
            return Ok((true, result?));
        }
        if images.is_empty() && crate::mcp::matches(input) {
            return Ok((
                true,
                crate::mcp::run(&self.session.library.cwd, input).await?,
            ));
        }
        if images.is_empty() && input == "/memory" {
            return Ok((
                true,
                serde_json::to_string_pretty(&self.session.library.notes()?)?,
            ));
        }
        if images.is_empty()
            && let Some(cmd) = harness::direct(input)
        {
            let paths = crate::code_preview::PathWatch::start(&self.session.library.cwd, cmd);
            crate::activity::show("Running Bash");
            let grant = crate::probe::approve(cmd).await?;
            let step = crate::code_preview::begin("verify",cmd);
            let (status, text) = tokio::task::block_in_place(|| {
                harness::run_approved(&mut self.session, input, cmd, grant)
            })?;
            if let Some(paths) = paths {
                paths.finish(step.as_ref(), status.success());
            }
            if let Some(step)=step{
                step.finish_output(status.success(), &text);
            }
            return Ok((
                status.success(),
                if status.success() {
                    text
                } else {
                    format!("{status}\n{text}")
                },
            ));
        }
        if self.api.as_ref().is_none_or(|api| {
            api.model != self.provider.model()
                || api.key != self.provider.credentials().ok().flatten()
        }) {
            self.api = Some(Api::connect(self.provider).await?)
        }
        let result = self
            .api
            .as_ref()
            .unwrap()
            .turn(&mut self.session, input, images)
            .await?;
        Ok((true, result))
    }
}

fn tls_dir() -> Result<std::path::PathBuf> {
    Ok(env::var_os("SUPERCODE_TLS")
        .map(Into::into)
        .unwrap_or(env::home_dir().context("no home")?.join(".supercode/tls")))
}

async fn console(agent: Shared) -> Result<()> {
    let mut term = crate::terminal::Terminal::new(Default::default())?;
    term.welcome("Server", &current_folder(&agent).await?);
    while !crate::STOP.is_cancelled() {
        let (editor, input) = tokio::task::spawn_blocking(move || {
            let input = term.read();
            (term, input)
        })
        .await?;
        term = editor;
        let Some((text, images)) = input? else { break };
        let result = crate::terminal::working(dispatch(&agent, &text, &images)).await;
        term.answer(result.map(|(_, output)| output))?;
    }
    Ok(())
}

pub async fn serve(
    session: Session,
    provider: crate::Provider,
    addr: SocketAddr,
    auth: crate::auth::Auth,
    headless: bool,
) -> Result<()> {
    let dir = tls_dir()?;
    if !dir.try_exists()? {
        crate::cli::init(None)?;
    }
    let cert = CertificateDer::from_pem_file(dir.join("server.pem"))
        .context("run supercode init first")?;
    let config = env::home_dir()
        .context("missing home")?
        .join(".supercode/tailscale.jsonl");
    let tailnet = crate::network::tailscale_origin(&config)?;
    let direct_web = tailnet.is_none();
    let addr = if tailnet.is_some() {
        "127.0.0.1:8743".parse()?
    } else {
        addr
    };
    let ips = crate::network::addresses(addr)?;
    let private_web = tailnet.is_some() && auth.has_owner();
    let origins = match tailnet {
        Some(origin) if auth.has_owner() => vec![origin],
        Some(_) => vec![
            "https://127.0.0.1:8743".to_owned(),
            "https://localhost:8743".to_owned(),
        ],
        None => crate::network::origins(&ips, addr.port()),
    };
    let cert = crate::network::lan_cert(&dir, &ips, cert)?;
    let key = PrivateKeyDer::from_pem_file(dir.join("server.key"))?;
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_file(dir.join("ca.pem"))?)?;
    let mut crypto = rustls::crypto::aws_lc_rs::default_provider();
    crypto.kx_groups = vec![rustls::crypto::aws_lc_rs::kx_group::X25519MLKEM768];
    let builder = ServerConfig::builder_with_provider(Arc::new(crypto))
        .with_protocol_versions(&[&rustls::version::TLS13])?;
    let mut h3 = builder
        .with_client_cert_verifier(
            WebPkiClientVerifier::builder_with_provider(
                Arc::new(roots),
                Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
            )
            .build()?,
        )
        .with_single_cert(vec![cert.clone()], key.clone_key())?;
    h3.alpn_protocols = vec![b"h3".to_vec()];
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(h3)?,
    ));
    let mut transport = quinn::TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_secs(5)));
    config.transport_config(Arc::new(transport));
    let endpoint = quinn::Endpoint::server(config, addr)?;
    let mut hub = crate::workspace::Hub::new(session, provider);
    if let Some(owner) = auth.workspace()? {
        hub.attach(owner)?
    }
    let agent = Arc::new(Mutex::new(hub));
    let native = agent.clone();
    let listener = endpoint.clone();
    tokio::spawn(async move {
        while let Some(incoming) = listener.accept().await {
            let state = native.clone();
            tokio::spawn(async move {
                if connection(incoming, state).await.is_err() && !crate::STOP.is_cancelled() {
                    crate::terminal::log("HTTP/3 connection failed".into())
                }
            });
        }
    });
    let mut web = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)?;
    web.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let app = crate::web::router(
        agent.clone(),
        origins.clone(),
        crate::library(provider)?,
        auth,
        None,
    )?;
    let app = if direct_web {
        crate::web_h3::serve(app, addr, web.clone())?
    } else {
        // Tailscale terminates TLS and advertises its own public transport.
        app
    };
    eprintln!(
        "SUPERCODE • https://{addr} • {} • TCP web / UDP HTTP/3",
        current_folder(&agent).await?
    );
    for origin in origins {
        if private_web {
            eprintln!("Tailscale HTTPS: {origin}");
            if let Some(url) = crate::network::tailscale_ip_url(&origin).await {
                eprintln!("Tailscale IP: {url} (diagnostic only, use DNS for HTTPS)");
            }
        } else {
            eprintln!("Web: {origin}");
        }
    }
    let handle = axum_server::Handle::new();
    let server = axum_server::bind_rustls(
        addr,
        axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(web)),
    )
    .handle(handle.clone())
    .serve(app.into_make_service());
    tokio::pin!(server);
    use std::io::{self, IsTerminal};
    let interactive = !headless && io::stdin().is_terminal() && io::stderr().is_terminal();
    #[cfg(unix)]
    let interactive = interactive
        && nix::unistd::tcgetpgrp(io::stdin())
            .ok()
            .is_none_or(|group| group == nix::unistd::getpgrp());
    let result = tokio::select! {
        result=&mut server=>{
            crate::STOP.cancel();
            return Ok(result?);
        },
        result=console(agent), if interactive=>result,
        _=crate::STOP.cancelled()=>Ok(()),
    };
    crate::STOP.cancel();
    crate::terminal::log("Closing Supercode…".into());
    endpoint.close(0u32.into(), b"server shutdown");
    handle.graceful_shutdown(Some(Duration::from_secs(2)));
    server.await?;
    let _ = tokio::time::timeout(Duration::from_millis(500), endpoint.wait_idle()).await;
    result
}

pub(crate) fn decode(data: &[u8]) -> Result<(String, Images)> {
    let msg = packed::read_message(
        data,
        message::ReaderOptions {
            traversal_limit_in_words: Some(2 * 1024 * 1024),
            nesting_limit: 8,
        },
    )?;
    let root = msg.get_root::<turn::Reader>()?;
    let list = root.get_images()?;
    ensure!(list.len() <= 4, "too many images");
    let mut images = Vec::new();
    for data in list {
        images.push(data?.to_vec());
    }
    images::validate(&images)?;
    Ok((root.get_prompt()?.to_str()?.to_owned(), images))
}
fn response(ok: bool, text: &str, base: &str, usage: &str) -> Result<Bytes> {
    let mut msg = message::Builder::new_default();
    let mut root = msg.init_root::<reply::Builder>();
    root.set_output(text);
    root.set_success(ok);
    root.set_cwd(base);
    root.set_usage(usage);
    let mut buf = vec![];
    packed::write_message(&mut buf, &msg)?;
    Ok(buf.into())
}
async fn current_folder(state: &Shared) -> Result<String> {
    let hub = state.lock().await;
    hub.base(hub.active)
}
async fn connection(incoming: quinn::Incoming, state: Shared) -> Result<()> {
    let mut conn =
        h3::server::Connection::<_, Bytes>::new(h3_quinn::Connection::new(incoming.await?)).await?;
    loop {
        let resolver = match conn.accept().await {
            Ok(Some(request)) => request,
            Ok(None) => break,
            Err(error) if error.is_h3_no_error() => break,
            Err(error) => return Err(error.into()),
        };
        let (req, mut stream) = resolver.resolve_request().await?;
        let run_id = req
            .headers()
            .get("x-supercode-run")
            .and_then(|v| v.to_str().ok()?.parse::<u128>().ok());
        if req.method() == "POST" && req.uri().path() == "/v1/cancel" {
            let id = run_id.context("Missing turn ID")?;
            let run = state
                .lock()
                .await
                .remote_runs
                .get(&id)
                .and_then(|r| r.upgrade());
            if let Some(run) = &run {
                run.cancel();
            }
            stream
                .send_response(
                    axum::http::Response::builder()
                        .status(if run.is_some() { 204 } else { 404 })
                        .body(())?,
                )
                .await?;
            stream.finish().await?;
            continue;
        }
        if req.method() == "GET" && req.uri().path() == "/v1/status" {
            let (label, usage) = if let Some(id) = run_id {
                state
                    .lock()
                    .await
                    .remote_runs
                    .get(&id)
                    .and_then(|w| w.upgrade())
                    .map(|a| (a.label(), a.usage()))
                    .unwrap_or_default()
            } else {
                ("ready".to_string(), String::new())
            };
            stream
                .send_response(
                    axum::http::Response::builder()
                        .header("content-type", MIME)
                        .body(())?,
                )
                .await?;
            stream
                .send_data(response(
                    true,
                    &label,
                    &current_folder(&state).await?,
                    &usage,
                )?)
                .await?;
            stream.finish().await?;
            continue;
        }
        ensure!(
            req.method() == "POST"
                && req.uri().path() == PATH
                && req.headers().get("content-type").is_some_and(|v| v == MIME),
            "expected packed POST /v1/turn"
        );
        let mut data = vec![];
        while let Some(mut chunk) = stream.recv_data().await? {
            ensure!(
                data.len() + chunk.remaining() <= 10 * 1024 * 1024,
                "oversize request"
            );
            data.extend_from_slice(&chunk.copy_to_bytes(chunk.remaining()));
        }
        let mut event = crate::audit::Event::start("http3-turn");
        let (input, images) = decode(&data)?;
        let run = crate::activity::Activity::new(false);
        if let Some(id) = run_id {
            let mut hub = state.lock().await;
            hub.remote_runs.retain(|_, w| w.strong_count() > 0);
            ensure!(!hub.remote_runs.contains_key(&id), "Turn ID in use");
            hub.remote_runs.insert(id, Arc::downgrade(&run));
        }
        let (ok, text) = run
            .clone()
            .scope(dispatch(&state, &input, &images))
            .await
            .unwrap_or_else(|e| (false, e.to_string()));
        event.status(i32::from(!ok));
        stream
            .send_response(
                axum::http::Response::builder()
                    .header("content-type", MIME)
                    .body(())?,
            )
            .await?;
        stream
            .send_data(response(
                ok,
                &text,
                &current_folder(&state).await?,
                &run.usage(),
            )?)
            .await?;
        stream.finish().await?;
    }
    Ok(())
}

pub struct Client {
    http: reqwest::Client,
    host: String,
}
impl Client {
    pub fn new(host: String) -> Result<Self> {
        let url = reqwest::Url::parse(&host)?;
        ensure!(
            url.scheme() == "https"
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none(),
            "expected https://HOST:PORT"
        );
        let dir = tls_dir()?;
        let id = [
        fs::read(dir.join("client.pem")).context("missing client credentials. Start supercode on this Mac first, or provision its TLS client files")?,
        fs::read(dir.join("client.key"))?,
    ]
    .concat();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .tls_certs_only([reqwest::Certificate::from_pem(&fs::read(
                dir.join("ca.pem"),
            )?)?])
            .identity(reqwest::Identity::from_pem(&id)?)
            .http3_prior_knowledge()
            .connect_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            http: client,
            host: host.trim_end_matches('/').to_owned(),
        })
    }
    pub async fn status(&self) -> Result<String> {
        let probe = || {
            let req = self
                .http
                .get(format!("{}/v1/status", self.host))
                .timeout(Duration::from_secs(5));
            self.request(req, None)
        };
        // A QUIC stream can reset after the response headers arrive. Retry
        // only the read-only startup probe, never a turn or cancellation.
        let mut result = probe().await;
        if let Err(err) = &result
            && let Some(http) = err.downcast_ref::<reqwest::Error>()
            && (http.is_body() || http.is_decode())
            && !http.is_timeout()
        {
            result = probe().await;
        }
        Ok(result
            .with_context(|| {
                format!(
                    "cannot connect to {} — start supercode in another terminal",
                    self.host
                )
            })?
            .1)
    }
    pub async fn cancel(&self, id: u128) -> Result<()> {
        // Each HTTP/3 connection processes a turn serially. Use a second
        // authenticated connection so cancellation can reach an active turn.
        let control = Self::new(self.host.clone())?;
        control
            .http
            .post(format!("{}/v1/cancel", self.host))
            .header("x-supercode-run", id.to_string())
            .version(reqwest::Version::HTTP_3)
            .timeout(Duration::from_secs(3))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
    pub async fn send(&self, input: &str, images: &Images, id: u128) -> Result<String> {
        images::validate(images)?;
        ensure!(input.len() <= 32768, "prompt exceeds 32 KiB");
        let mut data = vec![];
        let mut msg = message::Builder::new_default();
        let mut root = msg.init_root::<turn::Builder>();
        root.set_prompt(input);
        let mut list = root.init_images(images.len() as u32);
        for (i, data) in images.iter().enumerate() {
            list.set(i as u32, data);
        }
        packed::write_message(&mut data, &msg)?;
        let req = self
            .http
            .post(format!("{}{PATH}", self.host))
            .header("content-type", MIME)
            .header("x-supercode-run", id.to_string())
            .body(data);
        let shown = std::cell::Cell::new(0);
        let monitor = async {
            use std::io::IsTerminal;
            if !std::io::stderr().is_terminal() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
            let Ok(control) = Self::new(self.host.clone()) else {
                return;
            };
            let mut previous = String::new();
            loop {
                let progress = control
                    .http
                    .get(format!("{}/v1/status", self.host))
                    .header("x-supercode-run", id.to_string())
                    .timeout(Duration::from_secs(3));
                if let Ok((label, _)) = control.request(progress, Some(&shown)).await
                    && !label.is_empty()
                    && label != "ready"
                    && label != previous
                {
                    crate::activity::show(
                        label
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(160)
                            .collect::<String>(),
                    );
                    previous = label;
                }
                tokio::time::sleep(Duration::from_millis(900)).await;
            }
        };
        tokio::select! {
            result=self.request(req, Some(&shown))=>Ok(result?.0),
            _=async{monitor.await; std::future::pending::<()>().await}=>unreachable!()
        }
    }
    async fn request(
        &self,
        req: reqwest::RequestBuilder,
        shown: Option<&std::cell::Cell<usize>>,
    ) -> Result<(String, String)> {
        let res = req
            .version(reqwest::Version::HTTP_3)
            .send()
            .await?
            .error_for_status()?;
        ensure!(res.version() == reqwest::Version::HTTP_3, "HTTP/3 required");
        let data = res.bytes().await?;
        let msg = packed::read_message(data.as_ref(), Default::default())?;
        let result = msg.get_root::<reply::Reader>()?;
        if let Some(shown) = shown {
            // Status polls and the final response overlap. Print each call once.
            for line in result.get_usage()?.to_str()?.lines().skip(shown.get()) {
                let safe: String = line.chars().filter(|c| !c.is_control()).take(160).collect();
                crate::terminal::log(format!("  › {safe}"));
                shown.set(shown.get() + 1);
            }
        }
        let output = result.get_output()?.to_str()?;
        ensure!(result.get_success(), "remote turn failed: {output}");
        Ok((output.into(), result.get_cwd()?.to_str()?.into()))
    }
}
