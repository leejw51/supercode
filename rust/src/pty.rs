// User-directed foreground programs. Each terminal lives only in the owning
// server or interactive CLI process. No terminal data enters model history.
use anyhow::{Context, Result, ensure};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    collections::{HashMap, VecDeque},
    io::{Read, Write},
    sync::{Arc, Mutex, mpsc},
};
const LIMIT: usize = 64 * 1024;

#[derive(Default)]
pub struct Terminals(HashMap<i64, Terminal>);
struct Terminal {
    child: Box<dyn portable_pty::Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    input: mpsc::SyncSender<Vec<u8>>,
    tail: Arc<Mutex<VecDeque<u8>>>,
    _scratch: tempfile::TempDir,
    cwd: String,
    status: Option<u32>,
}
impl Drop for Terminal {
    fn drop(&mut self) {
        if self.status.is_some() {
            return;
        }
        #[cfg(unix)]
        if let Some(id) = self.child.process_id() {
            use nix::{
                sys::signal::{Signal, killpg},
                unistd::{Pid, getpgid},
            };
            let pid = Pid::from_raw(id as i32);
            if getpgid(Some(pid)) == Ok(pid) {
                let _ = killpg(pid, Signal::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn size(cols: u16, rows: u16) -> Result<PtySize> {
    ensure!(
        (10..=500).contains(&cols) && (2..=250).contains(&rows),
        "Invalid terminal size"
    );
    Ok(PtySize {
        cols,
        rows,
        ..Default::default()
    })
}
impl Terminal {
    fn launch(cwd: &str, script: &str) -> Result<Self> {
        ensure!(
            !script.trim().is_empty() && script.len() <= 8192,
            "Specify a foreground command"
        );
        crate::safety::check(script)?;
        let scratch = tempfile::tempdir()?;
        let shell = crate::platform::agent_bash(cwd, scratch.path())?;
        let mut cmd = CommandBuilder::new(shell.get_program());
        cmd.args(shell.get_args());
        cmd.args(["-c", script]);
        cmd.cwd(cwd);
        cmd.env_clear();
        for (key, value) in shell.get_envs() {
            if let Some(value) = value {
                cmd.env(key, value);
            }
        }
        cmd.env("TERM", "dumb");
        let pair = native_pty_system().openpty(size(100, 30)?)?;
        let mut read = pair.master.try_clone_reader()?;
        let mut write = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let (input, rx) = mpsc::sync_channel::<Vec<u8>>(8);
        let tail = Arc::new(Mutex::new(VecDeque::with_capacity(LIMIT)));
        let output = tail.clone();
        std::thread::spawn(move || {
            let mut buf = [0; 4096];
            while let Ok(n) = read.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut bytes = output.lock().unwrap();
                let trim = (bytes.len() + n).saturating_sub(LIMIT);
                bytes.drain(..trim);
                bytes.extend(&buf[..n]);
            }
        });
        std::thread::spawn(move || {
            while let Ok(data) = rx.recv() {
                if write.write_all(&data).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            master: pair.master,
            input,
            tail,
            _scratch: scratch,
            cwd: cwd.into(),
            status: None,
        })
    }
    fn read(&mut self) -> Result<String> {
        if self.status.is_none() {
            self.status = self.child.try_wait()?.map(|s| s.exit_code());
        }
        let state = self
            .status
            .map_or_else(|| "Running".to_owned(), |code| format!("Exited {code}"));
        let mut tail = self.tail.lock().unwrap();
        let text = String::from_utf8_lossy(tail.make_contiguous())
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect::<String>();
        Ok(format!("{state}\n{text}"))
    }
}
pub fn matches(input: &str) -> bool {
    input.split_whitespace().next() == Some("/pty")
}
impl Terminals {
    pub fn active(&self, id: i64) -> bool {
        self.0.contains_key(&id)
    }
    pub fn empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn handle(&mut self, id: i64, cwd: &str, input: &str) -> Result<String> {
        let args = input
            .trim()
            .strip_prefix("/pty")
            .context("Expected /pty")?
            .trim_start();
        let (op, value) = args.split_once(char::is_whitespace).unwrap_or((args, ""));
        if op == "start" {
            ensure!(!self.active(id), "Stop the previous terminal first");
            ensure!(self.0.len() < 8, "Terminal limit reached");
            self.0.insert(id, Terminal::launch(cwd, value)?);
            return Ok("Started · use /pty read".into());
        }
        if args == "stop" {
            self.0.remove(&id).context("No terminal in this session")?;
            return Ok("Stopped".into());
        }
        let terminal = self
            .0
            .get_mut(&id)
            .context("Use /pty start COMMAND first")?;
        ensure!(terminal.cwd == cwd, "Session folder changed");
        match op {
            "read" | "" => return terminal.read(),
            "resize" => {
                let (cols, rows) = value.split_once(' ').context("Expected columns and rows")?;
                terminal
                    .master
                    .resize(size(cols.parse()?, rows.trim().parse()?)?)?;
            }
            "send" | "interrupt" => {
                ensure!(value.len() <= 4096, "Input too long");
                crate::safety::check(value)?;
                let bytes = if op == "interrupt" {
                    vec![3]
                } else {
                    format!("{value}\n").into_bytes()
                };
                terminal
                    .input
                    .try_send(bytes)
                    .map_err(|_| anyhow::anyhow!("Terminal closed or input buffer full"))?;
            }
            _ => anyhow::bail!("Use /pty start, read, send, resize, interrupt or stop"),
        }
        Ok("OK".into())
    }
}

#[cfg(unix)]
#[test]
fn terminal_round_trip_and_replay() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cwd = root.path().to_str().unwrap();
    let mut terms = Terminals::default();
    terms.handle(
        7,
        cwd,
        "/pty start read value; stty size; echo result-$value; exit 7",
    )?;
    assert!(terms.handle(8, cwd, "/pty read").is_err());
    assert!(terms.handle(7, "another", "/pty read").is_err());
    assert!(terms.handle(7, cwd, "/pty resize 0 0").is_err());
    terms.handle(7, cwd, "/pty resize 88 31")?;
    terms.handle(7, cwd, "/pty send 하이")?;
    for _ in 0..100 {
        let output = terms.handle(7, cwd, "/pty read")?;
        if output.starts_with("Exited 7") && output.contains("result-하이") {
            assert!(output.contains("31 88"));
            assert_eq!(output, terms.handle(7, cwd, "/pty read")?);
            terms.handle(7, cwd, "/pty stop")?;
            assert!(terms.empty());
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    anyhow::bail!(
        "terminal did not respond: {}",
        terms.handle(7, cwd, "/pty read")?
    )
}

#[cfg(unix)]
#[test]
fn stopping_a_terminal_reaps_the_foreground_process() -> Result<()> {
    let root = tempfile::tempdir()?;
    let cwd = root.path().to_str().unwrap();
    let mut terms = Terminals::default();
    terms.handle(1, cwd, "/pty start exec sleep 30")?;
    let pid = terms.0[&1].child.process_id().context("Missing PTY PID")?;
    terms.handle(1, cwd, "/pty stop")?;
    assert_eq!(
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None),
        Err(nix::errno::Errno::ESRCH)
    );
    Ok(())
}
