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
    agent.lock().await.run(text, images).await
}
pub struct Agent {
    pub session: Session,
    pub provider: crate::Provider,
    pub api: Option<Api>,
}

impl Agent {
    pub fn history(&self) -> serde_json::Value {
        use serde_json::json;
        let rows: Vec<_> = self
            .session
            .items
            .iter()
            .filter_map(|item| {
                if item["role"] == "user" {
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
                    Some(json!(["command", args["command"]]))
                } else if item["type"] == "function_call_output" {
                    Some(json!(["shell", item["output"]]))
                } else if item["type"] == "message" {
                    Some(json!(["agent", item["content"][0]["text"]]))
                } else {
                    None
                }
            })
            .collect();
        json!({"cwd":self.session.library.cwd,"provider":self.provider.name(),"local":self.provider==crate::Provider::Ollama,"rows":rows})
    }
    pub async fn run(&mut self, input: &str, images: &Images) -> Result<(bool, String)> {
        let input = input.trim();
        ensure!(
            !input.is_empty() && input.len() <= 32768,
            "invalid prompt length"
        );
        if images.is_empty()
            && let Some(result) = self.session.library.slash(input)
        {
            return Ok((true, result?));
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
            let (status, text) =
                tokio::task::block_in_place(|| harness::run(&mut self.session, input, cmd))?;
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
        let result = dispatch(&agent, &text, &images).await;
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
fn response(ok: bool, text: &str, base: &str) -> Result<Bytes> {
    let mut msg = message::Builder::new_default();
    let mut root = msg.init_root::<reply::Builder>();
    root.set_output(text);
    root.set_success(ok);
    root.set_cwd(base);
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
        if req.method() == "GET" && req.uri().path() == "/v1/status" {
            stream
                .send_response(
                    axum::http::Response::builder()
                        .header("content-type", MIME)
                        .body(())?,
                )
                .await?;
            stream
                .send_data(response(true, "ready", &current_folder(&state).await?)?)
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
        let (ok, text) = dispatch(&state, &input, &images)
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
            .send_data(response(ok, &text, &current_folder(&state).await?)?)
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
            .timeout(Duration::from_secs(600))
            .build()?;
        Ok(Self {
            http: client,
            host: host.trim_end_matches('/').to_owned(),
        })
    }
    pub async fn status(&self) -> Result<String> {
        let req = self
            .http
            .get(format!("{}/v1/status", self.host))
            .timeout(Duration::from_secs(5));
        Ok(self
            .request(req)
            .await
            .with_context(|| {
                format!(
                    "cannot connect to {} — start supercode in another terminal",
                    self.host
                )
            })?
            .1)
    }
    pub async fn send(&self, input: &str, images: &Images) -> Result<String> {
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
            .body(data);
        Ok(self.request(req).await?.0)
    }
    async fn request(&self, req: reqwest::RequestBuilder) -> Result<(String, String)> {
        let res = req
            .version(reqwest::Version::HTTP_3)
            .send()
            .await?
            .error_for_status()?;
        ensure!(res.version() == reqwest::Version::HTTP_3, "HTTP/3 required");
        let data = res.bytes().await?;
        let msg = packed::read_message(data.as_ref(), Default::default())?;
        let result = msg.get_root::<reply::Reader>()?;
        let output = result.get_output()?.to_str()?;
        ensure!(result.get_success(), "remote turn failed: {output}");
        Ok((output.into(), result.get_cwd()?.to_str()?.into()))
    }
}
