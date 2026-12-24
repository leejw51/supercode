#![cfg_attr(windows, windows_subsystem = "windows")]
//! A private window on the bundled Supercode process. No shell or filesystem IPC.
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use tauri::{RunEvent, Url, WebviewUrl, WebviewWindowBuilder, webview::NewWindowResponse};

struct Backend(Child);

impl Backend {
    fn start() -> io::Result<(Self, Url)> {
        let exe =
            env::current_exe()?.with_file_name(format!("supercode{}", env::consts::EXE_SUFFIX));
        let dir = env::home_dir()
            .ok_or_else(|| io::Error::other("Missing home directory"))?
            .join("Supercode");
        fs::create_dir_all(&dir)?;
        let mut command = Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut backend = Self(
            command
                .arg("--desktop")
                .current_dir(dir)
                .env_remove("SUPERCODE_BIND")
                .env_remove("SUPERCODE_ASKPASS_SOCKET")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let pipe = backend.0.stdout.take().unwrap();
        let (send, recv) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            if BufReader::new(pipe).read_line(&mut line).is_ok() {
                let _ = send.send(line);
            }
        });
        let line = recv
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| io::Error::other("Supercode startup timed out"))?;
        let url =
            Url::parse(line.trim()).map_err(|_| io::Error::other("Supercode did not start"))?;
        if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") || url.port().is_none() {
            return Err(io::Error::other("Expected a loopback backend"));
        }
        Ok((backend, url))
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // Closing the pipe also works if macOS terminates the parent abruptly.
        drop(self.0.stdin.take());
        for _ in 0..60 {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (backend, url) = Backend::start()?;
    let child = Arc::new(Mutex::new(Some(backend)));
    let monitor = child.clone();
    let app = tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.clone()))
                .title("Supercode")
                .inner_size(1280., 840.)
                .min_inner_size(420., 520.)
                .incognito(true)
                .disable_drag_drop_handler()
                .on_navigation(move |next| {
                    next.origin() == url.origin() && next.path() == url.path()
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .build()?;
            let handle = app.handle().clone();
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(500));
                    let mut guard = monitor.lock().unwrap();
                    let Some(process) = guard.as_mut() else { break };
                    if !matches!(process.0.try_wait(), Ok(None)) {
                        drop(guard);
                        handle.exit(1);
                        break;
                    }
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(move |_, event| {
        if matches!(event, RunEvent::Exit) {
            child.lock().unwrap().take();
        }
    });
    Ok(())
}
