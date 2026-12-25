use crate::auth::Auth;
use anyhow::{Context, Result, ensure};
use axum::extract::ws::{Message, WebSocket};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::{sync::mpsc, time::timeout};

pub fn command(v: &Value) -> Result<CommandBuilder> {
    command_with_socket(v, None)
}
fn command_with_socket(v: &Value, socket: Option<&std::path::Path>) -> Result<CommandBuilder> {
    let host = v["host"].as_str().context("host")?;
    let user = v["user"].as_str().context("user")?;
    let port = u16::try_from(v["port"].as_u64().context("port")?)?;
    let valid = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.len() <= 253
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    ensure!(
        port != 0
            && !user.is_empty()
            && user.len() <= 253
            && !user.starts_with('-')
            && user
                .chars()
                .all(|c| c.is_alphanumeric() || "._-".contains(c))
            && (valid(host) || host.parse::<std::net::Ipv6Addr>().is_ok()),
        "invalid SSH destination"
    );
    #[cfg(unix)]
    let mut cmd = CommandBuilder::new("/usr/bin/ssh");
    #[cfg(windows)]
    let mut cmd = CommandBuilder::new(
        std::path::PathBuf::from(std::env::var_os("SystemRoot").context("SystemRoot")?)
            .join("System32/OpenSSH/ssh.exe"),
    );
    cmd.env_clear();
    #[cfg(windows)]
    for name in ["SystemRoot", "USERPROFILE", "TEMP", "PATH"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    for name in ["HOME", "USER", "SSH_AUTH_SOCK", "LANG"] {
        if let Some(val) = std::env::var_os(name) {
            cmd.env(name, val);
        }
    }
    cmd.env("TERM", "xterm-256color");
    let lang = std::env::var("LANG").unwrap_or_default();
    if !lang.to_ascii_lowercase().replace('-', "").ends_with("utf8") {
        cmd.env("LANG", "en_US.UTF-8");
    }
    if let Some(path) = socket {
        cmd.arg("-oControlMaster=yes");
        cmd.arg("-S");
        cmd.arg(path);
    }
    cmd.arg("-oSendEnv=LANG");
    // Use the host account's known_hosts even under a service-specific HOME.
    let hosts = std::env::home_dir()
        .context("HOME")?
        .join(".ssh/known_hosts");
    let path = hosts.to_str().context("invalid home directory")?;
    ensure!(
        !path.contains(['\n', '\r', '"', '%']),
        "unsupported home path"
    );
    cmd.arg(format!("-oUserKnownHostsFile=\"{path}\""));
    cmd.args([
        "-F",
        if cfg!(windows) { "none" } else { "/dev/null" },
        "-tt",
        "-a",
        "-x",
        "-e",
        "none",
        "-oStrictHostKeyChecking=ask",
        "-oConnectTimeout=15",
        "-oServerAliveInterval=30",
        "-oServerAliveCountMax=6",
        "-p",
        &port.to_string(),
        "-l",
        user,
        "--",
        host,
    ]);
    Ok(cmd)
}
fn size(v: &Value) -> PtySize {
    PtySize {
        rows: v["rows"].as_u64().unwrap_or(24).clamp(2, 200) as u16,
        cols: v["cols"].as_u64().unwrap_or(80).clamp(10, 500) as u16,
        ..Default::default()
    }
}

struct Process(Box<dyn portable_pty::Child + Send + Sync>);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// OpenSSH invokes this executable with a prompt. Its reply goes only to ssh via a pipe.
#[cfg(unix)]
pub fn askpass() -> Result<()> {
    let mut stream = std::os::unix::net::UnixStream::connect(
        std::env::var_os("SUPERCODE_ASKPASS_SOCKET").context("missing socket")?,
    )?;
    let prompt = std::env::args().nth(1).context("missing prompt")?;
    let kind = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    stream.write_all(json!({"prompt":prompt,"kind":kind}).to_string().as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = Vec::new();
    stream.take(4097).read_to_end(&mut answer)?;
    if answer.is_empty() {
        std::process::exit(1)
    }
    std::io::stdout().write_all(&answer)?;
    Ok(())
}

// The server owns the PTY and streams previous output in ordered pages.
use std::collections::HashMap;
use tokio::sync::broadcast;
type Rooms = HashMap<String, Arc<Room>>;
static ROOMS: std::sync::LazyLock<Mutex<Rooms>> = std::sync::LazyLock::new(Default::default);
struct Screen {
    ready: bool,
    archive: crate::scrollback::Archive,
    prompt: Option<Message>,
}
struct Project {
    path: String,
    reply: tokio::sync::oneshot::Sender<bool>,
}
struct Room {
    project: mpsc::Sender<Project>,
    input: mpsc::Sender<Message>,
    output: broadcast::Sender<Message>,
    screen: Mutex<Screen>,
    control: Mutex<Option<std::path::PathBuf>>,
    stop: tokio_util::sync::CancellationToken,
}
impl Room {
    fn home_result(&self, request: u64, ok: bool) {
        let _ = self.output.send(Message::Text(
            json!({"kind":"vibeHome","request":request,"ok":ok})
                .to_string()
                .into(),
        ));
    }
    fn emit(&self, msg: Message) {
        let mut screen = self.screen.lock().unwrap();
        match &msg {
            Message::Binary(bytes) => {
                if screen.ready && screen.prompt.is_none() && screen.archive.append(bytes).is_err()
                {
                    let _ = self
                        .output
                        .send(Message::Text(r#"{"kind":"archiveError"}"#.into()));
                }
            }
            Message::Text(_) => screen.prompt = Some(msg.clone()),
            _ => {}
        }
        let _ = self.output.send(msg);
    }
    fn answered(&self) {
        self.screen.lock().unwrap().prompt = None;
        let _ = self
            .output
            .send(Message::Text(r#"{"kind":"answered"}"#.into()));
    }
}
pub fn clear_screens(file: &std::path::Path) {
    for room in ROOMS.lock().unwrap().values() {
        if room.screen.lock().unwrap().archive.file == file {
            let _ = room
                .output
                .send(Message::Text(r#"{"kind":"clear"}"#.into()));
        }
    }
}
pub fn live(id: &str) -> bool {
    ROOMS.lock().unwrap().contains_key(id)
}
pub fn stop(id: &str) {
    if let Some(room) = ROOMS.lock().unwrap().remove(id) {
        room.stop.cancel()
    }
}
pub async fn bridge(mut socket: WebSocket, auth: Arc<Mutex<Auth>>, token: String) -> Result<()> {
    let Some(Ok(Message::Text(first))) = timeout(Duration::from_secs(10), socket.recv()).await?
    else {
        return Ok(());
    };
    let msg: Value = serde_json::from_str(&first)?;
    let id = msg["id"].as_str().context("tab")?.to_string();
    let room = {
        let guard = auth.lock().unwrap();
        ensure!(guard.valid(&token), "expired");
        let owner = guard.workspace()?.context("owner")?;
        let tabs = owner.ssh(&json!({"action":"tabs"}))?;
        let mut dest = tabs["rows"]
            .as_array()
            .context("tabs")?
            .iter()
            .find(|t| t["id"] == id)
            .context("unknown tab")?
            .clone();
        dest["cols"] = msg["cols"].clone();
        dest["rows"] = msg["rows"].clone();
        let mut rooms = ROOMS.lock().unwrap();
        if let Some(room) = rooms.get(&id) {
            room.clone()
        } else {
            ensure!(msg["resume"] != true, "session ended");
            let (input, rx) = mpsc::channel(64);
            let (project, projects) = mpsc::channel(1);
            let room = Arc::new(Room {
                project,
                input,
                output: broadcast::channel(512).0,
                control: Mutex::default(),
                screen: Mutex::new(Screen {
                    ready: false,
                    archive: crate::scrollback::Archive::new(
                        &owner.dir.join("vibeshell/queue.sqlite"),
                        &id,
                    )?,
                    prompt: None,
                }),
                stop: Default::default(),
            });
            rooms.insert(id.clone(), room.clone());
            let worker = room.clone();
            tokio::spawn(async move {
                let mut event = crate::audit::Event::start("ssh-session");
                let result = run(dest, &worker, rx, projects, owner).await;
                event.status(i32::from(result.is_err()));
                worker.stop.cancel();
                let mut rooms = ROOMS.lock().unwrap();
                if rooms.get(&id).is_some_and(|r| Arc::ptr_eq(r, &worker)) {
                    rooms.remove(&id);
                }
            });
            room
        }
    };
    let (mut out, history, prompt, ready) = {
        let screen = room.screen.lock().unwrap();
        (
            room.output.subscribe(),
            screen.archive.last()?,
            screen.prompt.clone(),
            screen.ready,
        )
    };
    let mut cursor = 0;
    while cursor < history {
        ensure!(auth.lock().unwrap().valid(&token), "expired");
        let (next, chunk) = room.screen.lock().unwrap().archive.page(cursor, history)?;
        if next == cursor {
            break;
        }
        cursor = next;
        socket.send(Message::Binary(chunk.into())).await?;
    }
    socket
        .send(Message::Text(
            json!({"kind":"live","ready":ready}).to_string().into(),
        ))
        .await?;
    if let Some(p) = prompt {
        socket.send(p).await?;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
    let mut pong = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _=room.stop.cancelled()=>break,
            _=tick.tick()=>if !auth.lock().unwrap().valid(&token){break},
            _=heartbeat.tick()=>{
                if pong.elapsed()>=Duration::from_secs(75){break}
                timeout(Duration::from_secs(5),socket.send(Message::Ping(bytes::Bytes::new()))).await??;
            }
            data=out.recv()=>{
                let Ok(data)=data else{break};
                timeout(Duration::from_secs(5),socket.send(data)).await??;
            },
            frame=socket.recv()=>{
                let data=match frame{
                    Some(Ok(Message::Pong(_)))=>{pong=tokio::time::Instant::now();continue},
                    Some(Ok(Message::Ping(_)))=>continue,
                    Some(Ok(data @ (Message::Binary(_)|Message::Text(_))))=>data,
                    _=>break
                };
                ensure!(auth.lock().unwrap().valid(&token),"expired");
                room.input.send(data).await?;
            }
        }
    }
    Ok(())
}
#[cfg(unix)]
type PromptStream = tokio::net::UnixStream;
#[cfg(windows)]
type PromptStream = tokio::io::DuplexStream;
#[cfg(windows)]
struct TerminalPrompts;
#[cfg(windows)]
impl TerminalPrompts {
    async fn accept(&self) -> std::io::Result<(PromptStream, ())> {
        std::future::pending().await
    }
}
async fn run(
    dest: Value,
    room: &Room,
    mut incoming: mpsc::Receiver<Message>,
    mut projects: mpsc::Receiver<Project>,
    owner: crate::workspace::Workspace,
) -> Result<()> {
    #[cfg(unix)]
    let private = tempfile::Builder::new()
        .prefix("sc-")
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in("/tmp")?;
    #[cfg(unix)]
    let socket = (dest["admin"] != true).then(|| private.path().join("mux"));
    #[cfg(windows)]
    let socket = None;
    let mut cmd = command_with_socket(&dest, socket.as_deref())?;
    *room.control.lock().unwrap() = socket;
    #[cfg(unix)]
    let prompts = {
        let path = private.path().join("ask");
        let prompts = tokio::net::UnixListener::bind(&path)?;
        cmd.env("SSH_ASKPASS_REQUIRE", "force");
        cmd.env("SSH_ASKPASS", std::env::current_exe()?);
        cmd.env("SUPERCODE_ASKPASS_SOCKET", &path);
        cmd.env("DISPLAY", ":0");
        prompts
    };
    // Windows OpenSSH prompts directly in the ConPTY terminal.
    #[cfg(windows)]
    let prompts = TerminalPrompts;
    let mut sudo = crate::ssh_prompt::Sudo::new();
    let mut deadline = None;
    let mut expiry = tokio::time::interval(Duration::from_secs(1));
    let mut admin_marker = None;
    if dest["admin"] == true {
        let marker = format!("SC-SUDO-{:032x}:", rand::random::<u128>());
        cmd.arg(format!("exec /usr/bin/sudo -p '{marker}' -i"));
        admin_marker = Some(marker);
    } else {
        cmd.arg(login_script(
            dest["cwd"].as_str().unwrap_or_default(),
            &owner.address,
            dest["id"].as_str().context("session id")?,
        )?);
    }
    let mut folders = FolderSignals::default();
    let mut entering: Option<Project> = None;
    let mut home_request: Option<u64> = None;
    let suffix = format!(
        "/.supercode/user/{}/vibeshell/{}",
        owner.address,
        dest["id"].as_str().context("session id")?
    );
    let mut last_folder = dest["cwd"].as_str().unwrap_or_default().to_string();
    let mut tail = Vec::new();
    let mut admin_pending: Option<String> = None;
    let mut pending: Option<(String, PromptStream)> = None;

    let pair = native_pty_system().openpty(size(&dest))?;
    let mut reader = pair.master.try_clone_reader()?;
    let mut writer = pair.master.take_writer()?;
    let _process = Process(pair.slave.spawn_command(cmd)?);
    drop(pair.slave);
    let (tx, mut output) = mpsc::channel(16);
    let (input, mut rx) = mpsc::channel::<bytes::Bytes>(16);
    std::thread::spawn(move || {
        let mut buf = [0; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0
                || tx
                    .blocking_send(bytes::Bytes::copy_from_slice(&buf[..n]))
                    .is_err()
            {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        while let Some(data) = rx.blocking_recv() {
            if writer.write_all(&data).is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            _=crate::STOP.cancelled()=>break,
            _=room.stop.cancelled()=>break,
            Some(job)=projects.recv()=>{
                if job.reply.is_closed() {continue}
                if dest["admin"]==true || pending.is_some() || admin_pending.is_some() || home_request.is_some()
                    || folders.prompt_home.is_none() || !crate::vibe::approved(&job.path)
                    || job.path != suffix {
                    let _=job.reply.send(false);
                    continue;
                }
                // An idle prompt already in this GUID folder needs no PTY input.
                // Echoing another long cd can scroll the actual run result away.
                if let Some(home) = &folders.prompt_home && last_folder == format!("{home}{suffix}") {
                    let _=job.reply.send(true);
                    continue;
                }
                folders.prompt_home=None;
                let command=format!("builtin cd -P -- \"$HOME{}\"\r",job.path);
                input.try_send(bytes::Bytes::from(command))?;
                entering=Some(job);
            },
            _=expiry.tick(),if deadline.is_some()=>{
                if deadline.is_some_and(|at|tokio::time::Instant::now()>=at){
                    room.answered();admin_pending=None;deadline=None;
                }
            },
            answer=prompts.accept(),if pending.is_none()=>{
                let (mut pipe,_)=answer?;
                let mut raw=Vec::new();
                timeout(Duration::from_secs(3),(&mut pipe).take(16384).read_to_end(&mut raw)).await??;
                let msg:Value=serde_json::from_slice(&raw)?;
                let prompt=msg["prompt"].as_str().context("prompt")?;
                let expected=format!("{}@{}'s password:",dest["user"].as_str().unwrap(),dest["host"].as_str().unwrap());
                let kind=if msg["kind"]=="confirm" || prompt.contains("yes/no"){ "confirm" }
                    else if prompt.trim().eq_ignore_ascii_case(&expected) {"password"}else{"manual"};
                let id=format!("{:032x}",rand::random::<u128>());
                room.emit(Message::Text(json!({"id":id,"prompt":prompt,"kind":kind}).to_string().into()));
                pending=Some((id,pipe));
            },
            data=output.recv()=>{
                let Some(data)=data else {break};
                if let Some(path)=folders.feed(&data){
                    let mut screen = room.screen.lock().unwrap();
                    if !screen.ready {
                        screen.ready = true;
                        let _ = room.output.send(Message::Text(r#"{"kind":"ready"}"#.into()));
                    }
                    drop(screen);
                    if path != last_folder {
                        let id=dest["id"].as_str().context("session id")?;
                        if owner.set_ssh_folder(id,&path).is_ok(){last_folder=path;}
                    }
                }
                if let Some(home) = &folders.prompt_home && let Some(job) = entering.take() {
                    let _=job.reply.send(last_folder == format!("{home}{}",job.path));
                }
                if let Some(home) = &folders.prompt_home && let Some(request) = home_request.take() {
                    room.home_result(request, last_folder == format!("{home}{suffix}"));
                }
                if admin_pending.is_some() && data.iter().any(|&c|c!=b' '){
                    room.answered();admin_pending=None;deadline=None;
                }
                if pending.is_none() && admin_pending.is_none() &&
                   let Some(cmd)=sudo.output(&data,dest["user"].as_str().unwrap_or_default()){
                    let id=format!("{:032x}",rand::random::<u128>());
                    room.emit(Message::Text(json!({"id":id,"kind":"sudo","prompt":cmd,"interactive":true}).to_string().into()));
                    admin_pending=Some(id);
                    deadline=Some(tokio::time::Instant::now()+Duration::from_secs(30));
                }
                if let Some(marker)=&admin_marker{
                    tail.extend_from_slice(&data);
                    if tail.windows(marker.len()).any(|s|s==marker.as_bytes()){
                        let id=format!("{:032x}",rand::random::<u128>());
                        room.emit(Message::Text(json!({"id":id,"kind":"sudo","prompt":"sudo -i"}).to_string().into()));
                        deadline=Some(tokio::time::Instant::now()+Duration::from_secs(30));
                        admin_pending=Some(id);
                        admin_marker=None;
                        tail.clear();
                    }else if tail.len()>marker.len(){tail.drain(..tail.len()-marker.len());}
                }
                room.emit(Message::Binary(data));
            },
            msg=incoming.recv()=>match msg.map(Ok::<_,()>){
                Some(Ok(Message::Binary(data)))=>{if admin_pending.is_none() && pending.is_none(){folders.prompt_home=None;sudo.input(&data);input.try_send(data)?;}},
                Some(Ok(Message::Text(frame)))=>{
                    let v:Value=serde_json::from_str(&frame)?;
                    if let Some(request) = v["vibeHome"].as_u64() {
                        let at_prompt = folders.prompt_home.as_ref();
                        if dest["admin"] == true || pending.is_some() || admin_pending.is_some() || home_request.is_some() {
                            room.home_result(request,false);
                        } else if v["onlyHome"] == true && at_prompt.is_none_or(|home| *home != last_folder) {
                            room.home_result(request,true);
                        } else if at_prompt.is_none() {
                            room.home_result(request,false);
                        } else {
                            folders.prompt_home=None;
                            home_request=Some(request);
                            let command=format!("builtin cd -P -- \"$HOME{suffix}\" && pwd\r");
                            input.try_send(bytes::Bytes::from(command))?;
                        }
                    } else if let Some(id)=v["reply"].as_str(){

                        if admin_pending.as_deref()==Some(id){
                            room.answered();admin_pending=None;
                            if deadline.take().is_none_or(|at|tokio::time::Instant::now()>=at)||v["manual"]==true{continue}
                            let value=v["value"].as_str().context("missing approval")?;
                            ensure!(!value.is_empty() && value.len()<=4096 && !value.chars().any(char::is_control),"invalid reply");
                            input.try_send(bytes::Bytes::from(format!("{value}\n")))?;
                            continue;
                        }
                        if pending.as_ref().is_none_or(|(expected,_)|expected!=id){continue}
                        room.answered();
                        let (expected,mut pipe)=pending.take().context("no prompt")?;
                        ensure!(id==expected,"wrong prompt");
                        if let Some(value)=v["value"].as_str(){
                            ensure!(value.len()<=4096&&!value.contains(['\n','\r','\0']),"invalid reply");
                            pipe.write_all(value.as_bytes()).await?;
                            pipe.write_all(b"\n").await?;
                        }
                    }else{pair.master.resize(size(&v))?;}
                },
                Some(Ok(Message::Pong(_)|Message::Ping(_)))=>{},
                _=>break
            }
        }
    }
    Ok(())
}

#[test]
fn ssh_destination_is_data() {
    use serde_json::json;
    for host in ["example.com", "::1", "127.0.0.1"] {
        assert!(command(&json!({"host":host,"user":"dev","port":22})).is_ok())
    }
    for host in ["", "-V", "host extra", "user@host", "a\nb"] {
        assert!(command(&json!({"host":host,"user":"dev","port":22})).is_err())
    }
}

// Bind a worker to the authenticated transport that the user selected.
// A missing control socket must never trigger a fresh login or a network fallback.
#[derive(Clone)]
pub struct Channel {
    room: std::sync::Weak<Room>,
    path: std::path::PathBuf,
    pub stop: tokio_util::sync::CancellationToken,
}
pub fn channel(id: &str) -> Result<Channel> {
    let room = ROOMS
        .lock()
        .unwrap()
        .get(id)
        .cloned()
        .context("Connect the SSH session first")?;
    {
        let screen = room.screen.lock().unwrap();
        ensure!(
            screen.ready && screen.prompt.is_none(),
            "Finish authentication first"
        );
    }
    let path = room
        .control
        .lock()
        .unwrap()
        .clone()
        .filter(|p| p.exists())
        .context("Reconnect using a standard Unix SSH session")?;
    Ok(Channel {
        room: Arc::downgrade(&room),
        path,
        stop: room.stop.clone(),
    })
}
impl Channel {
    // Display agent output in the same scrollback as manual SSH. No control
    // sequence from worker output can reach the terminal parser or PTY input.
    pub fn transcript(&self, text: &str) {
        if let Some(room) = self.room.upgrade() {
            let clean: String = text
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect();
            room.emit(Message::Binary(
                format!("\r\n{}\r\n", clean.replace('\n', "\r\n")).into(),
            ));
        }
    }
    pub async fn enter_project(&self, path: &str) -> Result<()> {
        #[cfg(test)]
        if self.path.is_dir() || self.path.ends_with("transport.sock") {
            return Ok(());
        }
        let room = self.room.upgrade().context("Terminal disconnected")?;
        let (reply, rx) = tokio::sync::oneshot::channel();
        room.project
            .try_send(Project {
                path: path.to_owned(),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Terminal busy"))?;
        ensure!(
            timeout(Duration::from_secs(10), rx).await??,
            "Return to an idle shell to change folder"
        );
        Ok(())
    }

    #[cfg(test)]
    pub fn fixture(home: std::path::PathBuf) -> Self {
        Self {
            room: Default::default(),
            path: home,
            stop: Default::default(),
        }
    }

    pub fn command(&self) -> tokio::process::Command {
        #[cfg(test)]
        if self.path.is_dir() {
            let mut shell = tokio::process::Command::new("/bin/bash");
            shell
                .env_clear()
                .env("HOME", &self.path)
                .env("PATH", "/usr/bin:/bin")
                .arg("-s")
                .kill_on_drop(true);
            return shell;
        }
        let mut cmd = tokio::process::Command::new("/usr/bin/ssh");
        cmd.env_clear()
            .args(["-F", "/dev/null", "-T", "-S"])
            .arg(&self.path)
            .args([
                "-oBatchMode=yes",
                "-oProxyCommand=/usr/bin/false",
                "-oClearAllForwardings=yes",
                "--",
                "vibe-session",
                "exec /bin/bash --noprofile --norc -s",
            ])
            .kill_on_drop(true);
        cmd
    }
}

// OSC notifications arrive on the PTY, including when there are no browser subscribers.
#[derive(Default)]
struct FolderSignals {
    prompt_home: Option<String>,
    pending: Vec<u8>,
    escape: bool,
    reading: bool,
}
impl FolderSignals {
    fn feed(&mut self, bytes: &[u8]) -> Option<String> {
        let mut last = None;
        for &byte in bytes {
            if self.escape && byte == b']' {
                self.pending.clear();
                self.reading = true;
            } else if self.reading && (byte == 7 || self.escape && byte == b'\\') {
                if let Some(home) = self.pending.strip_prefix(b"1337;SupercodePrompt=") {
                    self.prompt_home = std::str::from_utf8(home)
                        .ok()
                        .filter(|v| v.starts_with('/'))
                        .map(str::to_owned);
                }
                if let Some(path) = Self::parse(&self.pending) {
                    last = Some(path);
                }
                self.reading = false;
                self.pending.clear();
            } else if self.reading && byte != 27 {
                if self.pending.len() < 16384 {
                    self.pending.push(byte)
                } else {
                    self.reading = false;
                    self.pending.clear();
                }
            }
            self.escape = byte == 27;
        }
        last
    }
    fn parse(bytes: &[u8]) -> Option<String> {
        let osc = std::str::from_utf8(bytes).ok()?;
        let path = if let Some(p) = osc.strip_prefix("1337;CurrentDir=") {
            p.to_string()
        } else {
            let uri = osc.strip_prefix("7;file://")?;
            percent_encoding::percent_decode_str(&uri[uri.find('/')?..])
                .decode_utf8()
                .ok()?
                .into_owned()
        };
        (path.starts_with('/') && path.len() <= 4096 && !path.chars().any(char::is_control))
            .then_some(path)
    }
}

fn login_script(cwd: &str, owner: &str, terminal: &str) -> Result<String> {
    ensure!(
        crate::vibe::approved(&format!("/.supercode/user/{owner}/vibeshell/{terminal}")),
        "invalid session workspace"
    );
    ensure!(
        cwd.is_empty()
            || cwd.starts_with('/') && cwd.len() <= 4096 && !cwd.chars().any(char::is_control),
        "invalid SSH folder"
    );
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
    Ok(format!(
        "exec /bin/sh -c {} supercode {} {} {}",
        quote(include_str!("ssh-start.sh")),
        quote(cwd),
        quote(owner),
        quote(terminal)
    ))
}

#[test]
fn split_folder_signals_and_quoted_login() -> Result<()> {
    let mut f = FolderSignals::default();
    assert_eq!(f.feed(b"hello\x1b]7;file://server/work/a%"), None);
    assert_eq!(f.feed(b"20b\x1b\\"), Some("/work/a b".into()));
    assert_eq!(
        f.feed("\x1b]1337;CurrentDir=/한글/it's\x07".as_bytes()),
        Some("/한글/it's".into())
    );
    assert_eq!(f.feed(b"\x1b]1337;CurrentDir=/bad\npath\x07"), None);
    let path = "/work/a' ; echo injected; '";
    let args = shell_words::split(&login_script(path, "desktop", &"a".repeat(32))?)?;
    assert_eq!(args.len(), 8);
    assert_eq!(args[5], path);
    Ok(())
}

#[cfg(unix)]
#[test]
fn ssh_login_uses_private_guid_or_saved_folder() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp = tempfile::tempdir()?;
    let home = temp.path().canonicalize()?.join("remote home");
    std::fs::create_dir(&home)?;
    let shell = home.join("test-shell");
    std::fs::write(&shell, "#!/bin/sh\npwd -P\n")?;
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o700))?;
    let login = |id: &str, cwd: &str| -> Result<_> {
        Ok(std::process::Command::new("/bin/sh")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &home)
            .env("SHELL", &shell)
            .args([
                "-c",
                include_str!("ssh-start.sh"),
                "supercode",
                cwd,
                "desktop",
                id,
            ])
            .output()?)
    };
    let root = home.join(".supercode/user/desktop/vibeshell");
    let id = "a".repeat(32);
    let folder = root.join(&id);
    for cwd in ["", home.to_str().unwrap()] {
        let result = login(&id, cwd)?;
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout)?,
            format!("\x1b]1337;CurrentDir={0}\x07{0}\n", folder.display())
        );
    }
    let saved = folder.join("saved folder");
    std::fs::create_dir(&saved)?;
    assert!(
        String::from_utf8(login(&id, saved.to_str().unwrap())?.stdout)?
            .ends_with(&format!("{}\n", saved.display()))
    );
    let other = "b".repeat(32);
    symlink(&folder, root.join(&other))?;
    assert!(!login(&other, "")?.status.success());
    Ok(())
}
