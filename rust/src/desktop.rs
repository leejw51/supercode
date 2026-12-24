// The parent receives the launch capability only through its private stdout pipe.
// Desktop never starts the CLI's public listener, HTTP/3 or Tailscale integration.
use crate::{Provider, STOP, auth::Auth, workspace::Hub};
use anyhow::Result;
use std::{
    io::{Read, Write},
    sync::Arc,
};
use tokio::{net::TcpListener, sync::Mutex};

pub async fn serve(provider: Provider) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let prefix = format!(
        "/{}",
        alloy_primitives::hex::encode(rand::random::<[u8; 32]>())
    );
    let auth = Auth::desktop(prefix.clone());
    let owner = crate::workspace::Workspace::desktop()?;
    let session = match Hub::restore(&owner, provider)? {
        Some(session) => session,
        None => crate::session(provider, false)?,
    };
    let mut hub = Hub::new(session, provider);
    hub.attach(owner)?;
    let launch = format!("{origin}{prefix}/index.html");
    let app = crate::web::router(
        Arc::new(Mutex::new(hub)),
        vec![origin],
        crate::library(provider)?,
        auth,
        Some(prefix),
    )?
    .layer(axum::middleware::map_response(
        |mut r: axum::response::Response| async move {
            r.headers_mut()
                .insert("referrer-policy", "no-referrer".parse().unwrap());
            r
        },
    ));
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        STOP.cancel();
    });
    println!("{launch}");
    std::io::stdout().flush()?;
    tokio::select! {
        result=axum::serve(listener,app).into_future()=>result?,
        _=STOP.cancelled()=>{}
    }
    Ok(())
}
