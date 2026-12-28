// Only direct session commands can register hooks. Never load commands from
// the checkout or interpolate a model response into a configured command.
use crate::{activity, harness, journal, store::Session};
use anyhow::{Result, ensure};
use rusqlite::params;
use serde_json::json;
use std::time::Duration;

#[derive(Default)]
pub struct Hooks {
    pub before: Option<String>,
    pub after: Option<String>,
}

fn validate(command: &str) -> Result<()> {
    ensure!(
        !command.is_empty() && command.len() <= 2048 && !command.chars().any(char::is_control),
        "Use a single Bash line up to 2048 bytes"
    );
    ensure!(
        crate::access::parse(command)?.is_none(),
        "Hooks cannot request additional folders"
    );
    crate::privacy::check_command(&json!(command))?;
    crate::safety::check(command)
}

pub fn load(s: &Session) -> Result<Hooks> {
    let mut hooks = Hooks::default();
    let mut q = s
        .library
        .db
        .prepare("SELECT stage,command FROM edit_hooks WHERE session=? AND cwd=?")?;
    let mut rows = q.query(params![s.id, s.library.cwd])?;
    while let Some(row) = rows.next()? {
        let cmd = row.get(1)?;
        match row.get_ref(0)?.as_str()? {
            "before" => hooks.before = Some(cmd),
            "after" => hooks.after = Some(cmd),
            _ => anyhow::bail!("Invalid hook stage"),
        }
    }
    Ok(hooks)
}

pub fn configure(s: &Session, args: &str) -> Result<String> {
    let args = args.trim();
    if args.is_empty() {
        let h = load(s)?;
        return Ok(format!(
            "Before edit • {}\nAfter edit • {}",
            h.before.as_deref().unwrap_or("off"),
            h.after.as_deref().unwrap_or("off")
        ));
    }
    if args == "clear" {
        s.library.db.execute(
            "DELETE FROM edit_hooks WHERE session=? AND cwd=?",
            params![s.id, s.library.cwd],
        )?;
        return Ok("Edit hooks removed for this session and folder.".into());
    }
    let (stage, cmd) = args.split_once(' ').unwrap_or_default();
    ensure!(
        matches!(stage, "before" | "after"),
        "Usage: /hook before COMMAND | /hook after COMMAND | /hook clear"
    );
    let cmd = cmd.trim();
    validate(cmd)?;
    s.library.db.execute(
        "INSERT INTO edit_hooks(session,cwd,stage,command) VALUES(?,?,?,?)
        ON CONFLICT(session,cwd,stage) DO UPDATE SET command=excluded.command",
        params![s.id, s.library.cwd, stage, cmd],
    )?;
    Ok(format!(
        "Saved {stage} hook for local AI edits in this session and folder. Use /hook clear to remove it."
    ))
}

pub async fn run(command: &str, stage: &str, cwd: &str, call: &str) -> Result<bool> {
    validate(command)?;
    activity::approve_web_command(command).await?;
    activity::show(format!("⚙ Running {stage} edit hook"));
    journal::record("hook_start", json!({"stage":stage,"call":call}))?;
    let scratch = tempfile::tempdir()?;
    let outcome =
        harness::scoped_execute(command, cwd, &scratch, Some(Duration::from_secs(30)), None);
    let code = outcome.as_ref().ok().and_then(|(status, _)| status.code());
    journal::record("hook_end", json!({"stage":stage,"call":call,"status":code}))?;
    ensure!(!activity::cancelled(), "Cancelled");
    Ok(outcome?.0.success())
}
