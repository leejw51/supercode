use anyhow::{Result, ensure};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub folder: String,
    pub command: String,
}

pub(crate) fn parse(command: &str) -> Result<Option<Request>> {
    let Some(raw) = command.trim().strip_prefix("/access ") else {
        return Ok(None);
    };
    let req: Request = serde_json::from_str(raw)?;
    let path = &req.folder;
    ensure!(
        path.starts_with('/')
            && path.len() <= 1024
            && path[1..].split('/').count() >= 2
            && path[1..].split('/').all(|p| !p.is_empty()
                && !p.starts_with('.')
                && p.trim() == p
                && p.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)))
            && !matches!(
                path.split('/').nth(1),
                Some(
                    "etc"
                        | "dev"
                        | "proc"
                        | "sys"
                        | "bin"
                        | "sbin"
                        | "usr"
                        | "System"
                        | "Library"
                        | "Applications"
                        | "root"
                )
            )
            && !path.starts_with("/private/etc")
            && !path.starts_with("/private/var/db"),
        "Specify an absolute project folder without links or hidden directories"
    );
    ensure!(
        !req.command.trim().is_empty()
            && req.command.len() <= 32768
            && !req
                .command
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
        "Invalid scoped command"
    );
    crate::safety::check(&req.command)?;
    crate::privacy::check_command(&serde_json::json!([path, req.command]))?;
    Ok(Some(req))
}

pub(crate) fn ask() -> bool {
    crate::settings::read()
        .map(|s| s["ASK_EXTERNAL_FOLDER"] != false)
        .unwrap_or(true)
}

pub(crate) fn validate_local(path: &Path, root: &Path) -> Result<()> {
    ensure!(
        path.is_dir()
            && path.canonicalize()? == path
            && !root.canonicalize()?.starts_with(path)
            && !std::env::home_dir().is_some_and(|h| h.starts_with(path)),
        "Expected a separate canonical project directory"
    );
    Ok(())
}

#[test]
fn scoped_request_validates_before_approval() {
    let request = |folder: &str, command: &str| {
        parse(&format!(
            "/access {}",
            serde_json::json!({"folder":folder,"command":command})
        ))
    };
    for path in [
        "/",
        "../test",
        "/tmp/../work",
        "/tmp/.ssh",
        "/tmp/test\nname",
        "/etc/ssh",
    ] {
        assert!(request(path, "pwd").is_err());
    }
    assert!(request("/tmp/project", "rm data").is_err());
    assert!(request("/tmp/project", "pwd").unwrap().is_some());
    assert!(parse("pwd").unwrap().is_none());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn grant_is_limited_to_one_folder_and_invocation() -> Result<()> {
    let work = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    let extra = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let path = extra.path().canonicalize()?;
    let path = path.to_str().unwrap();
    let cmd = format!("echo allowed > {path}/data && cat {path}/data");
    let run = |cmd: &str, grant: Option<&str>| {
        crate::harness::scoped_execute(cmd, work.path().to_str().unwrap(), &scratch, None, grant)
    };
    assert!(!run(&cmd, None)?.0.success());
    assert!(run(&cmd, Some(path))?.0.success());
    assert!(
        !run(
            &format!("echo denied > {}/data", other.path().display()),
            Some(path)
        )?
        .0
        .success()
    );
    assert!(!run(&cmd, None)?.0.success());
    Ok(())
}
