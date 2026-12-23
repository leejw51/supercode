use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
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

pub fn listen() -> io::Result<()> {
    // A separate signal reader also wakes shutdown while Bash or stdin is blocking.
    let mut signals = Signals::new([SIGINT, SIGTSTP, SIGTERM])?;
    thread::spawn(move || {
        if signals.forever().next().is_some() {
            STOP.cancel();
        }
    });
    Ok(())
}

pub fn wait_child(mut child: Child) -> io::Result<ExitStatus> {
    while !STOP.is_cancelled() {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(20));
    }
    // Bash owns this process group. Give its foreground pipeline time to clean up.
    let group = Pid::from_raw(child.id() as i32);
    let _ = killpg(group, Signal::SIGTERM);
    let _ = killpg(group, Signal::SIGCONT);
    thread::sleep(Duration::from_millis(300));
    let _ = killpg(group, Signal::SIGKILL);
    child.wait()
}
