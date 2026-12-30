// Browser QUIC has its own UDP socket. The native /v1 transport remains mTLS-only.
use anyhow::{Context, Result};
use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Version},
};
use bytes::{Buf, Bytes};
use http_body_util::BodyExt;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tower::ServiceExt;

pub fn serve(app: Router, addr: SocketAddr, mut tls: rustls::ServerConfig) -> Result<Router> {
    tls.alpn_protocols = vec![b"h3".to_vec()];
    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    let port = std::env::var("SUPERCODE_WEB_H3_PORT")
        .ok()
        .map(|s| s.parse::<u16>())
        .transpose()?
        .unwrap_or(0);
    let endpoint = quinn::Endpoint::server(config, SocketAddr::new(addr.ip(), port))?;
    let port = endpoint.local_addr()?.port();
    let alt = HeaderValue::from_str(&format!("h3=\":{port}\"; ma=300"))?;
    let app = app.layer(axum::middleware::from_fn(
        move |req: axum::extract::Request, next: axum::middleware::Next| {
            let alt = alt.clone();
            async move {
                let protocol = match req.version() {
                    Version::HTTP_3 => "HTTP/3",
                    Version::HTTP_2 => "HTTP/2",
                    _ => "HTTP/1.1",
                };
                let mut response = next.run(req).await;
                response.headers_mut().insert("alt-svc", alt);
                response
                    .headers_mut()
                    .insert("x-supercode-protocol", HeaderValue::from_static(protocol));
                response
            }
        },
    ));
    let service = app.clone();
    eprintln!("Browser HTTP/3 UDP port {port}");
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _=crate::STOP.cancelled()=>break,
                incoming=endpoint.accept()=>{
                    let Some(incoming)=incoming else{break};
                    let service=service.clone();
                    tokio::spawn(async move{let _=connection(incoming,service).await;});
                }
            }
        }
        endpoint.close(0u32.into(), b"shutdown");
    });
    Ok(app)
}

async fn connection(incoming: quinn::Incoming, app: Router) -> Result<()> {
    let conn = tokio::time::timeout(Duration::from_secs(10), incoming).await??;
    let mut h3 = h3::server::Connection::<_, Bytes>::new(h3_quinn::Connection::new(conn)).await?;
    while let Some(resolver) = h3.accept().await? {
        // Each browser request owns a stream. A live feed must never block cancel or login.
        let app = app.clone();
        tokio::spawn(async move {
            let (request, stream) =
                tokio::time::timeout(Duration::from_secs(15), resolver.resolve_request()).await??;
            let (mut send, recv) = stream.split();
            let body = futures_util::stream::try_unfold(recv, |mut recv| async move {
                let Some(mut buf) = recv.recv_data().await? else {
                    return Ok::<_, h3::error::StreamError>(None);
                };
                let data = buf.copy_to_bytes(buf.remaining());
                Ok(Some((data, recv)))
            });
            let response = app
                .oneshot(request.map(|_| Body::from_stream(body)))
                .await
                .context("router")?;
            let (mut parts, mut body) = response.into_parts();
            parts.version = Version::HTTP_3;
            for name in ["connection", "transfer-encoding", "keep-alive", "upgrade"] {
                parts.headers.remove(name);
            }
            send.send_response(axum::http::Response::from_parts(parts, ()))
                .await?;
            while let Some(frame) = body.frame().await {
                if let Ok(data) = frame?.into_data() {
                    send.send_data(data).await?;
                }
            }
            send.finish().await?;
            Ok::<(), anyhow::Error>(())
        });
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
async fn live_feed_over_quic() -> Result<()> {
    use axum::{http::Request, routing::post};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let temp = tempfile::tempdir()?;
    let dir = temp.path().join("tls");
    let status = std::process::Command::new("bash")
        .arg("certs.sh")
        .env("SUPERCODE_TLS", &dir)
        .status()?;
    assert!(status.success());
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(
        vec![CertificateDer::from_pem_file(dir.join("server.pem"))?],
        PrivateKeyDer::from_pem_file(dir.join("server.key"))?,
    )?;
    let run = crate::activity::Activity::web(false);
    let activity = run.clone();
    let app = Router::new().route(
        "/api",
        post(move |payload: String| {
            let activity = activity.clone();
            async move {
                assert_eq!(payload, "subscribe");
                crate::live::response(
                    &activity,
                    Arc::new(std::sync::Mutex::new(crate::auth::Auth::desktop(
                        "test".into(),
                    ))),
                    "test".into(),
                )
            }
        }),
    );
    let app = serve(app, "127.0.0.1:0".parse()?, tls)?;
    let probe = app.oneshot(Request::get("/").body(Body::empty())?).await?;
    let alt = probe.headers()["alt-svc"].to_str()?;
    let port = alt.split('"').nth(1).unwrap().trim_start_matches(':');
    let client = reqwest::Client::builder()
        .no_proxy()
        .tls_certs_only([reqwest::Certificate::from_pem(&std::fs::read(
            dir.join("ca.pem"),
        )?)?])
        .http3_prior_knowledge()
        .timeout(Duration::from_secs(8))
        .build()?;
    let url = format!("https://127.0.0.1:{port}");
    let mut response = client
        .post(format!("{url}/api"))
        .version(Version::HTTP_3)
        .body("subscribe")
        .send()
        .await?;
    assert_eq!(response.version(), Version::HTTP_3);
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["x-supercode-protocol"], "HTTP/3");
    assert_eq!(response.chunk().await?.unwrap(), "{}\n");
    // The open subscription must not stall a second request on this connection.
    assert_eq!(
        client
            .get(format!("{url}/v1/status"))
            .version(Version::HTTP_3)
            .send()
            .await?
            .status(),
        404
    );
    for text in ["안", "안녕"] {
        crate::activity::CURRENT.sync_scope(run.clone(), || {
            crate::live::publish("writing", text.chars().count(), text)
        });
        let mut buf = Vec::new();
        while !buf.ends_with(b"\n") {
            buf.extend(response.chunk().await?.context("early EOF")?);
        }
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&buf)?["coding"]["text"],
            text
        );
    }
    Ok(())
}
