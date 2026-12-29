// Operational events use literals and numeric outcomes only. Never log Debug, errors or payloads.
use anyhow::{Context, Result};
use std::time::Instant;
use tracing_subscriber::{Layer, filter::filter_fn, layer::SubscriberExt};

pub fn init() -> Result<()> {
    let dir = std::env::home_dir()
        .context("home")?
        .join(".supercode/logs");
    crate::platform::private_dir(&dir)?;
    let file = crate::platform::append(&dir.join("events.jsonl"))?;
    let layer = tracing_subscriber::fmt::layer()
        .json()
        .with_target(false)
        .with_writer(std::sync::Mutex::new(file))
        .with_filter(filter_fn(|m| {
            m.target() == "supercode::audit" && m.is_event()
        }));
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))?;
    Ok(())
}
pub struct Event(&'static str, Instant, i32);
impl Event {
    pub fn start(name: &'static str) -> Self {
        Self(name, Instant::now(), -1)
    }
    pub fn status(&mut self, status: i32) {
        self.2 = status
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        tracing::info!(
            event = self.0,
            status = self.2,
            elapsed_ms = self.1.elapsed().as_millis() as u64
        );
    }
}
pub fn action(name: &str) -> &'static str {
    const NAMES: &[&str] = &[
        "login",
        "logout",
        "challenge",
        "state",
        "run",
        "cancel",
        "settings",
        "configure",
        "replace-key",
        "models",
        "ssh-assist",
        "vault-list",
        "vault-read",
        "vault-write",
        "vault-delete",
        "favorite",
        "favorites",
        "unfavorite",
        "tabs",
        "vibe-start",
        "vibe-status",
        "vibe-stop",
        "vibe-approve",
        "vibe-answer",
        "answer-question",
        "vibe-clear",
        "vibe-clear-node",
        "vibe-revise",
        "vibe-clear-master",
        "grid-tabs",
        "duplicate-tab",
        "open-tab",
        "select-tab",
        "close-tab",
        "preferences",
        "appearance",
        "dashboard",
        "tag",
        "search",
        "record",
        "upload",
        "save",
        "delete",
        "new-session",
        "switch-session",
        "rename-session",
        "clear-session",
        "revise-context",
        "server-status",
        "session-usage",
        "session-manager",
        "archive-session",
        "restore-session",
        "sessions",
        "folders",
        "album",
        "album-tag",
        "disconnect",
        "capture",
        "tab-folder",
        "ssh-view",
        "rename-tab",
        "master",
    ];
    NAMES
        .iter()
        .copied()
        .find(|a| *a == name)
        .unwrap_or("unknown")
}

pub fn recent() -> Result<serde_json::Value> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(
        std::env::home_dir()
            .context("home")?
            .join(".supercode/logs/events.jsonl"),
    )?;
    file.seek(SeekFrom::Start(
        file.metadata()?.len().saturating_sub(1024 * 1024),
    ))?;
    let mut tail = Vec::new();
    file.take(1024 * 1024).read_to_end(&mut tail)?;
    let rows=tail.split(|b|*b==b'\n').rev().filter_map(|l|{
        let row:serde_json::Value=serde_json::from_slice(l).ok()?;
        let f=&row["fields"];
        let status=f["status"].as_i64()?;
        Some(serde_json::json!({"time":row["timestamp"],"event":f["event"],"status":status,"ms":f["elapsed_ms"],"ok":status==0||(200..400).contains(&status)}))
    }).take(500).collect::<Vec<_>>();
    Ok(serde_json::json!({"rows":rows}))
}
