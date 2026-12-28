use anyhow::{Result, ensure};
#[cfg(unix)]
use nix::ifaddrs::getifaddrs;
use rustls::pki_types::CertificateDer;
use std::{
    collections::BTreeSet,
    io::Write,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::Path,
    process::Command,
};

pub fn bind(owner: bool, requested: Option<SocketAddr>) -> Result<SocketAddr> {
    let default = if owner && cfg!(unix) {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    let address = requested.unwrap_or_else(|| SocketAddr::new(default.into(), 8743));
    ensure!(
        owner || address.ip().is_loopback(),
        "remote binding requires OWNER_WALLET in ~/.supercode/.env. Start supercode without --bind for local setup"
    );
    ensure!(
        address.port() != 0,
        "specify a nonzero port for the shared TCP and UDP listeners"
    );
    Ok(address)
}

pub fn addresses(addr: SocketAddr) -> Result<BTreeSet<IpAddr>> {
    if !addr.ip().is_unspecified() {
        return Ok([addr.ip()].into());
    }
    let mut ips = BTreeSet::new();
    #[cfg(windows)]
    ips.insert(Ipv4Addr::LOCALHOST.into());
    #[cfg(unix)]
    for interface in getifaddrs()? {
        if let Some(s) = interface.address {
            if addr.is_ipv4() {
                if let Some(ip) = s.as_sockaddr_in() {
                    ips.insert(ip.ip().into());
                }
            } else if let Some(ip) = s.as_sockaddr_in6() {
                ips.insert(ip.ip().into());
            }
        }
    }
    Ok(ips)
}

pub fn origins(ips: &BTreeSet<IpAddr>, port: u16) -> Vec<String> {
    if let Ok(origin) = std::env::var("SUPERCODE_ORIGIN") {
        return vec![origin];
    }
    let mut names: Vec<_> = ips
        .iter()
        .map(|ip| match ip {
            IpAddr::V4(_) => ip.to_string(),
            IpAddr::V6(_) => format!("[{ip}]"),
        })
        .collect();
    if ips.iter().any(IpAddr::is_loopback) {
        names.push("localhost".into())
    }
    names
        .into_iter()
        .map(|name| {
            if port == 443 {
                format!("https://{name}")
            } else {
                format!("https://{name}:{port}")
            }
        })
        .collect()
}

// Extend only the bundled, localhost-only setup. Keep the on-disk leaf and CA unchanged.
pub fn lan_cert(
    dir: &Path,
    ips: &BTreeSet<IpAddr>,
    original: CertificateDer<'static>,
) -> Result<CertificateDer<'static>> {
    let extra: Vec<_> = ips
        .iter()
        .filter(|ip| !ip.is_loopback())
        .map(|ip| format!("IP:{ip}"))
        .collect();
    if extra.is_empty() {
        return Ok(original);
    }
    let ext = std::fs::read_to_string(dir.join("server.ext")).unwrap_or_default();
    if !ext
        .trim_end()
        .ends_with("subjectAltName=DNS:localhost,IP:127.0.0.1")
        || !dir.join("ca.key").is_file()
    {
        eprintln!(
            "Using existing TLS certificate. Connect using a name or IP covered by that certificate."
        );
        return Ok(original);
    }
    let mut conf = tempfile::NamedTempFile::new()?;
    writeln!(
        conf,
        "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1,{}",
        extra.join(",")
    )?;
    let serial = format!("0x{:032x}", rand::random::<u128>());
    let result = Command::new("openssl")
        .current_dir(dir)
        .args([
            "x509",
            "-in",
            "server.pem",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-set_serial",
            &serial,
            "-days",
            "30",
            "-clrext",
            "-outform",
            "DER",
            "-extfile",
        ])
        .arg(conf.path())
        .output()?;
    ensure!(
        result.status.success(),
        "cannot prepare LAN certificate: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout.into())
}

/// A configured Serve proxy owns external TLS. Keep the upstream on loopback.
fn tailnet_address(origin: &str) -> Option<(&str, u16)> {
    let authority = origin.strip_prefix("https://")?;
    match authority.split_once(':') {
        None => Some((authority, 443)),
        Some((host, value)) => {
            let port = value.parse::<u16>().ok()?;
            (port >= 1024 && port.to_string() == value).then_some((host, port))
        }
    }
}

pub fn tailscale_origin(path: &Path) -> Result<Option<String>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let origin = data["origin"].as_str().unwrap_or_default();
    let (host, _) =
        tailnet_address(origin).ok_or_else(|| anyhow::anyhow!("invalid Tailscale HTTPS origin"))?;
    ensure!(
        host.ends_with(".ts.net")
            && host.split('.').count() == 4
            && host.split('.').all(|part| !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')),
        "invalid Tailscale HTTPS origin"
    );
    Ok(Some(origin.to_owned()))
}

#[test]
fn private_origin_only() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("tailscale.jsonl");
    assert_eq!(tailscale_origin(&file)?, None);
    for origin in [
        "https://a.example.ts.net",
        "https://a.example.ts.net:9443",
        "https://a.example.ts.net:10443",
        "https://a.example.ts.net:0",
        "https://a.example.ts.net:65536",
        "https://a.example.ts.net:9443/path",
        "https://a.example.ts.net:9443:9443",
        "https://a.example.ts.net.evil",
        "https://@b.example.ts.net",
        "http://a.example.ts.net",
        "https://*.example.ts.net",
    ] {
        std::fs::write(&file, serde_json::json!({"origin":origin}).to_string())?;
        assert_eq!(
            tailscale_origin(&file).is_ok(),
            matches!(
                origin,
                "https://a.example.ts.net"
                    | "https://a.example.ts.net:9443"
                    | "https://a.example.ts.net:10443"
            )
        );
    }
    Ok(())
}

/// Resolve the configured Serve hostname, since a Mac can have several VPN interfaces.
pub async fn tailscale_ip_url(origin: &str) -> Option<String> {
    let (host, port) = tailnet_address(origin)?;
    let mut addresses = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .ok()?
    .ok()?;
    let url = addresses.find_map(|addr| tailnet_url(addr.ip()))?;
    Some(if port == 443 {
        url
    } else {
        format!("{url}:{port}")
    })
}

fn tailnet_url(ip: IpAddr) -> Option<String> {
    match ip {
        IpAddr::V4(v4) if matches!(v4.octets(), [100, 64..=127, _, _]) => {
            Some(format!("https://{v4}"))
        }
        _ => None,
    }
}

#[test]
fn only_tailscale_ipv4_urls() {
    assert_eq!(
        tailnet_url("100.64.0.1".parse().unwrap()).as_deref(),
        Some("https://100.64.0.1")
    );
    for addr in ["100.63.255.255", "100.128.0.1", "127.0.0.1", "::1"] {
        assert_eq!(tailnet_url(addr.parse().unwrap()), None);
    }
}
