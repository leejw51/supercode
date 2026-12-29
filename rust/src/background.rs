// A private output file follows the lifetime of the inherited descriptors.
// No PID-based signalling, shell interpolation or replay of unfinished commands.
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};

fn path(id: &str) -> Result<PathBuf> {
    ensure!(
        uuid::Uuid::parse_str(id)?.to_string() == id,
        "Invalid job ID"
    );
    let dir = std::env::home_dir()
        .context("Missing home")?
        .join(".supercode/jobs");
    crate::platform::private_dir(&dir)?;
    Ok(dir.join(format!("{id}.log")))
}
pub fn launch(
    agent: crate::cli::Agent,
    choice: Option<crate::Provider>,
    words: Vec<String>,
) -> Result<()> {
    let text = words.join(" ");
    ensure!(!text.trim().is_empty(), "Provide a task");
    let id = crate::album::guid();
    let log = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path(&id)?)?;
    log.lock()?;
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("run");
    if let Some(p) = choice {
        cmd.args(["--provider", p.name()]);
    }
    if agent.local {
        cmd.arg("--local");
    }
    if agent.resume {
        cmd.arg("--resume");
    }
    cmd.arg("--")
        .arg(text)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is async-signal-safe and runs in the child before exec.
    unsafe {
        cmd.pre_exec(|| {
            if nix::libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let _worker = cmd.spawn()?;
    println!("{id}");
    Ok(())
}

pub async fn follow(id: &str) -> Result<()> {
    let mut file = File::options()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path(id)?)?;
    ensure!(file.metadata()?.is_file(), "Expected job log");
    loop {
        let done = match file.try_lock_shared() {
            Ok(()) => true,
            Err(std::fs::TryLockError::WouldBlock) => false,
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        };
        io::copy(&mut file, &mut io::stdout())?;
        io::stdout().flush()?;
        if done {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}
