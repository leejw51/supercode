// A verified dependency can offer one small, reviewable source file. Transport
// stays in the same confined SSH command channel as the worker.
use super::{Batch, Target, probe_project, quote};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha3::{Digest, Sha3_256};
use std::time::Duration;

const LIMIT: usize = 8192;
fn validate(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 96
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && matches!(
                name.rsplit_once('.').map(|p| p.1),
                Some(
                    "rs" | "py"
                        | "go"
                        | "c"
                        | "h"
                        | "cpp"
                        | "js"
                        | "html"
                        | "css"
                        | "json"
                        | "md"
                        | "txt"
                        | "sql"
                )
            ),
        "Offer a single source filename at the project root"
    );
    Ok(())
}
fn check(bytes: &[u8]) -> Result<&str> {
    ensure!((1..=LIMIT).contains(&bytes.len()), "Expected 1–8192 bytes");
    let s = std::str::from_utf8(bytes)?;
    ensure!(
        !s.chars()
            .any(|c| (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
        "Unsupported source characters"
    );
    crate::privacy::check_command(&serde_json::json!(s))?;
    Ok(s)
}
async fn invoke(t: &Target, name: &str, args: &str) -> Result<String> {
    validate(name)?;
    let command = format!(
        "PATH=/opt/homebrew/bin:/usr/bin python3 -I -S -c {} {} {}",
        quote(include_str!("artifact.py")),
        quote(name),
        args
    );
    let (code, out) =
        tokio::time::timeout(Duration::from_secs(20), probe_project(t, &command)).await??;
    ensure!(
        code == 0,
        "File transfer unavailable or conflicted. Check Python 3, permissions, links and destination."
    );
    Ok(out.trim().into())
}
async fn read(t: &Target, name: &str) -> Result<Vec<u8>> {
    let encoded = invoke(t, name, "").await?;
    let bytes = STANDARD.decode(encoded)?;
    check(&bytes)?;
    Ok(bytes)
}
async fn publish(t: &Target, name: &str, bytes: &[u8]) -> Result<()> {
    check(bytes)?;
    let digest = format!("{:x}", Sha3_256::digest(bytes));
    let ack = invoke(t, name, &format!("{} {}", STANDARD.encode(bytes), digest)).await?;
    ensure!(
        ack == digest,
        "Publication unconfirmed. Inspect before retrying."
    );
    Ok(())
}
pub(super) async fn transfer(
    batch: &Batch,
    from: &Target,
    to: &Target,
    name: &str,
) -> Result<String> {
    validate(name)?;
    ensure!(from.id != to.id, "Invalid source");
    let bytes = read(from, name).await?;
    let text = check(&bytes)?;
    let digest = format!("{:x}", Sha3_256::digest(&bytes));
    batch.approvals.ask(&format!("Copy {name} from node {:02} to {:02} for use by its AI ({})? Existing files will not be replaced. Review the entire file before approving.\nSHA3-256 {digest}\n\n{text}",from.slot,to.slot,batch.mode)).await?;
    ensure!(
        !batch.stop.is_cancelled() && !to.channel.stop.is_cancelled(),
        "Stopped"
    );
    ensure!(
        read(from, name).await? == bytes,
        "Offered file changed. Request new approval."
    );
    publish(to, name, &bytes).await?;
    Ok(serde_json::json!({"artifact":name,"sha3_256":digest,"bytes":bytes.len()}).to_string())
}
#[cfg(test)]
pub(super) async fn exercise(batch: &Batch, from: &Target, to: &Target) -> Result<()> {
    let data = read(from, "marker.txt").await?;
    ensure!(super::execute(from, "cp marker.txt offer.txt").await?.0 == 0);
    for allow in [false, true] {
        let answer = async {
            loop {
                if let Some(q) = batch.approvals.approval() {
                    let prompt = q["command"].as_str().unwrap();
                    assert!(prompt.contains("SHA3-256") && prompt.contains(check(&data).unwrap()));
                    batch
                        .approvals
                        .decide(q["id"].as_str().unwrap(), allow)
                        .unwrap();
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(transfer(batch, from, to, "offer.txt"), answer)
        })
        .await?;
        if allow {
            assert!(result?.contains("sha3_256"));
            assert_eq!(read(to, "offer.txt").await?, data);
        } else {
            assert!(result.is_err());
            ensure!(super::execute(to, "test ! -e offer.txt").await?.0 == 0);
        }
    }
    ensure!(invoke(to, "received.txt", "YWJj invalid").await.is_err());
    publish(to, "received.txt", &data).await?;
    ensure!(read(to, "received.txt").await? == data);
    ensure!(publish(to, "received.txt", b"changed").await.is_err());
    ensure!(read(to, "received.txt").await? == data);
    ensure!(super::execute(to, "ln -s marker.txt alias.txt").await?.0 == 0);
    ensure!(read(to, "alias.txt").await.is_err());
    ensure!(publish(to, "alias.txt", &data).await.is_err());
    Ok(())
}
#[test]
fn artifact_rejects_unsafe_names_and_data() {
    for name in [
        "../a.rs", "a/b.rs", "/a.rs", ".env", "a'$.rs", "a.key", "-a.rs",
    ] {
        assert!(validate(name).is_err())
    }
    assert!(validate("lib.rs").is_ok());
    assert!(check(&[0]).is_err());
    assert!(check(&vec![65; LIMIT + 1]).is_err());
}
