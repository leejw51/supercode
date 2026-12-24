#[cfg(unix)]
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
#[cfg(unix)]
use signal_hook::{
    consts::{SIGINT, SIGTERM, SIGTSTP},
    iterator::Signals,
};
use std::{
    io,
    process::{Child, ExitStatus},
    sync::LazyLock,
    thread,
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub static STOP: LazyLock<CancellationToken> = LazyLock::new(CancellationToken::new);

#[cfg(windows)]
pub fn listen() -> io::Result<()> {
    ctrlc::set_handler(crate::activity::interrupt).map_err(io::Error::other)
}
#[cfg(unix)]
pub fn listen() -> io::Result<()> {
    // A separate signal reader also wakes shutdown while Bash or stdin is blocking.
    let mut signals = Signals::new([SIGINT, SIGTSTP, SIGTERM])?;
    thread::spawn(move || {
        for signal in signals.forever() {
            if signal == SIGTERM {
                STOP.cancel();
                break;
            }
            crate::activity::interrupt();
        }
    });
    Ok(())
}

pub fn wait_child(
    mut child: Child,
    timeout: Option<Duration>,
    mut tick: impl FnMut(Duration),
) -> io::Result<(ExitStatus, bool)> {
    let start = std::time::Instant::now();
    let mut expired = false;
    let mut next = Duration::from_millis(450);
    while !crate::activity::cancelled() {
        if let Some(status) = child.try_wait()? {
            return Ok((status, false));
        }
        if timeout.is_some_and(|limit| start.elapsed() >= limit) {
            expired = true;
            break;
        }
        if start.elapsed() >= next {
            tick(start.elapsed());
            next = start.elapsed() + Duration::from_millis(500);
        }
        thread::sleep(Duration::from_millis(20));
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .output();
        let _ = child.kill();
    }
    #[cfg(unix)]
    {
        // Bash owns this process group. Give its foreground pipeline time to clean up.
        let group = Pid::from_raw(child.id() as i32);
        let _ = killpg(group, Signal::SIGTERM);
        let _ = killpg(group, Signal::SIGCONT);
        thread::sleep(Duration::from_millis(300));
        let _ = killpg(group, Signal::SIGKILL);
    }
    Ok((child.wait()?, expired))
}
