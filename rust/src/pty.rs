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
        Ok(format!("{state}\n{}", self.output()))
    }
    fn output(&self) -> String {
        let mut tail = self.tail.lock().unwrap();
        String::from_utf8_lossy(tail.make_contiguous())
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect::<String>()
    }
}
// A server has its own terminal so an AI command can never read or stop the
// user's interactive PTY. The session owns the process group and bounded log.
#[derive(Default)]
pub struct Server(Option<(Terminal, u16)>);

// Check only the process group created for this command. A URL printed in
// a log, or an unrelated server already listening, cannot complete the turn.
#[cfg(target_os = "macos")]
fn listener(group: u32) -> Option<u16> {
    let result = std::process::Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-g",
            &group.to_string(),
            "-iTCP",
            "-sTCP:LISTEN",
            "-Fn",
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .find_map(|line| {
            let (host, port) = line.strip_prefix('n')?.rsplit_once(':')?;
            matches!(host, "127.0.0.1" | "*" | "0.0.0.0")
                .then(|| port.parse().ok())
                .flatten()
        })
}

impl Server {
    #[cfg(target_os = "macos")]
    pub fn launcher(command: &str) -> bool {
        if command.contains(['\n', ';', '|', '&', '<', '>', '`', '$']) {
            return false;
        }
        let words = command.split_whitespace().collect::<Vec<_>>();
        let words = words.strip_prefix(&["exec"]).unwrap_or(&words);
        matches!(
            words,
            ["make"]
                | ["make", "run" | "serve" | "dev", ..]
                | ["cargo" | "go", "run", ..]
                | [
                    "npm" | "yarn" | "pnpm" | "bun",
                    "start" | "dev" | "serve",
                    ..
                ]
                | ["npm" | "pnpm" | "bun", "run", "start" | "dev" | "serve", ..]
                | ["python3" | "python", "-m", "http.server", ..]
                | ["node", "server.js" | "server.mjs", ..]
                | ["uvicorn" | "vite", ..]
                | ["flask", "run", ..]
                | ["trunk", "serve", ..]
        )
    }

    #[cfg(target_os = "macos")]
    pub fn foreground(&mut self, cwd: &str, command: &str, seconds: u64) -> Result<(i32, String)> {
        use std::time::{Duration, Instant};
        if let Some((term, _)) = &mut self.0 {
            term.read()?;
            ensure!(
                term.status.is_some(),
                "Server already running. Use /server status or /server stop"
            );
        }
        let mut term = Terminal::launch(cwd, command)?;
        let group = term.child.process_id().context("Missing process group")?;
        let start = Instant::now();
        let mut next = Duration::from_millis(200);
        loop {
            ensure!(!crate::activity::cancelled(), "Cancelled");
            if let Some(exit) = term.child.try_wait()? {
                term.status = Some(exit.exit_code());
                std::thread::sleep(Duration::from_millis(30));
                return Ok((exit.exit_code() as i32, term.output()));
            }
            if start.elapsed() >= Duration::from_secs(seconds) {
                return Ok((
                    124,
                    format!("Command timed out after {seconds}s\n{}", term.read()?),
                ));
            }
            if start.elapsed() >= next {
                if let Some(port) = listener(group)
                    && term.child.try_wait()?.is_none()
                {
                    self.0 = Some((term, port));
                    return Ok((0, server_state(port, true)));
                }
                next = start.elapsed() + Duration::from_millis(450);
                crate::activity::show(format!("Running · {}s", start.elapsed().as_secs()));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    pub fn active(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(term, _)| term.status.is_none())
    }

    pub fn matches(input: &str) -> bool {
        input.split_whitespace().next() == Some("/server")
    }

    pub fn snapshot(&mut self, cwd: &str) -> Result<Option<serde_json::Value>> {
        let Some((term, port)) = &mut self.0 else {
            return Ok(None);
        };
        if term.cwd != cwd {
            return Ok(None);
        }
        if term.status.is_none() {
            term.status = term.child.try_wait()?.map(|s| s.exit_code());
        }
        Ok(Some(serde_json::json!({"port":port,"exit":term.status})))
    }

    pub async fn handle(&mut self, cwd: &str, input: &str) -> Result<String> {
        let args = input.trim().strip_prefix("/server").unwrap_or("").trim();
        if args == "stop" {
            let (mut terminal, _) = self.0.take().context("No server in this session")?;
            let _ = terminal.input.try_send(vec![3]);
            for _ in 0..10 {
                if terminal.child.try_wait()?.is_some() {
                    terminal.status = Some(0);
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
            return Ok("Server stopped".into());
        }
        let listening = |port: u16| {
            std::net::TcpStream::connect_timeout(
                &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                std::time::Duration::from_millis(50),
            )
            .is_ok()
        };
        if matches!(args, "status" | "logs") {
            let (term, port) = self.0.as_mut().context("No server in this session")?;
            ensure!(
                term.cwd == cwd,
                "Server belongs to another folder. Use /server stop first."
            );
            let log = term.read()?;
            if args == "logs" {
                return Ok(log);
            }
            ensure!(term.status.is_none(), "Server exited. Use /server logs");
            return Ok(server_state(*port, listening(*port)));
        }
        let (port, cmd) = args
            .strip_prefix("start ")
            .and_then(|s| s.trim_start().split_once(char::is_whitespace))
            .context(
                "Use /server start PORT COMMAND, /server status, /server logs or /server stop",
            )?;
        let port = port.parse::<u16>()?;
        ensure!(port != 0, "Specify a nonzero loopback port");
        if let Some((term, _)) = &mut self.0 {
            term.read()?;
            ensure!(
                term.status.is_some(),
                "Server already running. Use /server status or /server stop"
            );
        }
        ensure!(!listening(port), "Port {port} is already in use");
        let mut term = Terminal::launch(cwd, cmd)?;
        let start = std::time::Instant::now();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            ensure!(!crate::activity::cancelled(), "Cancelled");
            if term.child.try_wait()?.is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                anyhow::bail!(
                    "Server command exited during startup. Use a foreground command.\n{}",
                    term.read()?
                );
            }
            let ready = listening(port);
            if ready || start.elapsed() >= std::time::Duration::from_secs(2) {
                self.0 = Some((term, port));
                return Ok(server_state(port, ready));
            }
        }
    }
}
fn server_state(port: u16, ready: bool) -> String {
    let state = if ready {
        "Listening"
    } else {
        "Starting · port not ready yet"
    };
    format!(
        "{state} · http://127.0.0.1:{port} (server host)\n/server status · /server logs · /server stop"
    )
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
