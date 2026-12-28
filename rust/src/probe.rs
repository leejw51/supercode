use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::path::Path;

pub fn matches(input: &str) -> bool {
    matches!(
        input.split_whitespace().next(),
        Some("/service-test" | "/ui-probe")
    )
}

pub fn recording(command: &str) -> bool {
    matches!(command.trim().split_once(char::is_whitespace), Some(("/ui-probe",raw)) if serde_json::from_str::<Value>(raw).is_ok_and(|s| s["video"]==true))
}

// Use the original descriptor, never a path supplied by shell output.
pub fn save_video(mut source: std::fs::File, cwd: &Path) -> Result<String> {
    use std::io::{Read, Seek};
    let len = source.metadata()?.len();
    ensure!(
        (12..=128 * 1024 * 1024).contains(&len),
        "Missing MP4 or recording exceeds 128 MiB"
    );
    source.rewind()?;
    let mut header = [0; 8];
    source.read_exact(&mut header)?;
    ensure!(&header[4..] == b"ftyp", "Invalid MP4");
    source.rewind()?;
    let mut dest = tempfile::NamedTempFile::new_in(cwd)?;
    ensure!(
        std::io::copy(&mut Read::by_ref(&mut source).take(len), &mut dest)? == len,
        "Incomplete recording"
    );
    let name = format!("supercode-demo-{}.mp4", crate::album::guid());
    dest.persist_noclobber(cwd.join(&name))?;
    source.rewind()?;
    let _ = crate::activity::CURRENT.try_with(|run| {
        if run.questions.is_some() {
            run.recordings.lock().unwrap().push((name.clone(), source));
        }
    });
    Ok(name)
}

pub fn needs_approval(command: &str) -> bool {
    let Some(("/ui-probe", raw)) = command.trim().split_once(char::is_whitespace) else {
        return false;
    };
    serde_json::from_str::<Value>(raw)
        .is_ok_and(|s| s["video"] == true || s["browserCache"] == true)
}

pub struct BrowserGrant(std::path::PathBuf);
impl BrowserGrant {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

// This grant never authorizes a general shell outside the workspace.
pub async fn approve(command: &str) -> Result<Option<BrowserGrant>> {
    if !needs_approval(command) {
        return Ok(None);
    }
    crate::safety::check(command)?;
    crate::privacy::check_command(&serde_json::json!(command))?;
    let (_, params) = command.trim().split_once(char::is_whitespace).unwrap();
    let spec: Value = serde_json::from_str(params)?;
    let cache = if spec["browserCache"] == true {
        let home = std::env::home_dir()
            .context("Missing home")?
            .canonicalize()?;
        let path = home.join(if cfg!(target_os = "macos") {
            "Library/Caches/ms-playwright"
        } else {
            ".cache/ms-playwright"
        });
        ensure!(
            path.is_dir() && path.canonicalize()? == path,
            "Playwright browser cache unavailable. Install Chromium or use a project-local browser."
        );
        Some(BrowserGrant(path))
    } else {
        None
    };
    let recording = if spec["video"] == true {
        " Record the test page as MP4 in this project and save a private copy in Album for signed-in web review."
    } else {
        ""
    };
    let access = if cache.is_some() {
        " Allow this command read-only access to the Playwright browser cache."
    } else {
        ""
    };
    crate::activity::approve_folder(&format!(
        "Allow one Playwright run?{recording}{access}\n{command}"
    ))
    .await?;
    Ok(cache)
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

pub fn script(input: &str) -> Result<String> {
    let (mode, params) = input
        .trim()
        .split_once(char::is_whitespace)
        .context("Expected JSON parameters")?;
    let spec: Value = serde_json::from_str(params)?;
    let field = |name: &str| {
        spec[name]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("Expected start, ready and check scripts")
    };
    let check = if mode == "/ui-probe" {
        let steps = spec["steps"].as_array().context("Missing browser steps")?;
        ensure!(
            !steps.is_empty() && steps.len() <= 32,
            "Expected 1 to 32 steps"
        );
        format!(
            "node - {} <<'SUPERCODE_PROBE'\n{}\nSUPERCODE_PROBE\n",
            STANDARD.encode(params),
            include_str!("../scripts/ui-probe.cjs")
        )
    } else {
        field("check")?.to_owned()
    };
    if mode == "/ui-probe" && spec.get("start").is_none() {
        return Ok(check);
    }
    let start = quoted(field("start")?);
    let ready = quoted(field("ready")?);
    Ok(format!(
        r#"set -e
bash --noprofile --norc -c {start} &
pid=$!
cleanup() {{
  kill -TERM "$pid" 2>/dev/null || true
  for i in {{1..10}}; do kill -0 "$pid" 2>/dev/null || break; sleep .05; done
  kill -KILL "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}}
trap cleanup EXIT
for i in {{1..100}}; do
  kill -0 "$pid" 2>/dev/null || {{ echo 'Service exited before readiness' >&2; exit 1; }}
  if bash --noprofile --norc -c {ready} >/dev/null 2>&1; then
    echo 'Service ready'
    bash --noprofile --norc -c {}
    exit $?
  fi
  sleep .1
done
echo 'Service readiness timed out' >&2
exit 124"#,
        quoted(&check)
    ))
}

#[test]
#[cfg(unix)]
fn service_lifecycle_and_failure_propagation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    let cwd = tmp.path().to_str().unwrap();
    for check in ["test -s ready", "exit 23"] {
        let spec = serde_json::json!({"start":"echo $$ > ready; exec sleep 15","ready":"test -s ready","check":check});
        let (status, text) = crate::harness::agent_execute(
            &format!("/service-test {spec}"),
            cwd,
            &scratch,
            Some(std::time::Duration::from_secs(5)),
        )?;
        assert!(text.contains("Service ready"));
        assert_eq!(
            status.code(),
            Some(if check.starts_with("test") { 0 } else { 23 })
        );
        let pid = std::fs::read_to_string(tmp.path().join("ready"))?
            .trim()
            .parse()?;
        assert_eq!(
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
            Err(nix::errno::Errno::ESRCH)
        );
        std::fs::remove_file(tmp.path().join("ready"))?;
    }
    Ok(())
}

#[tokio::test]
async fn recording_approval_is_mandatory_and_single_use() -> Result<()> {
    let command = r#"/ui-probe {"video":true,"url":"http://localhost","steps":[{"action":"visible","selector":"main"}]}"#;
    assert!(needs_approval(command));
    assert!(!needs_approval("echo test"));
    assert!(approve(command).await.is_err());
    let run = crate::activity::Activity::web(false);
    for allow in [false, true] {
        let answer = async {
            let prompt = run.approval().unwrap();
            assert!(prompt["command"].as_str().unwrap().contains("MP4"));
            let id = prompt["id"].as_str().unwrap();
            run.decide(id, allow).unwrap();
            assert!(run.decide(id, true).is_err());
        };
        let (result, ()) = tokio::join!(biased;run.clone().scope(approve(command)),answer);
        assert_eq!(result.is_ok(), allow);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "Requires project Playwright, locally installed Chromium and FFmpeg"]
async fn sandbox_browser_video() -> Result<()> {
    let root = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    let cwd = root.path().to_str().unwrap();
    let modules = root.path().join("node_modules");
    std::fs::create_dir(&modules)?;
    for dep in ["playwright", "playwright-core"] {
        ensure!(
            std::process::Command::new("cp")
                .arg("-R")
                .arg(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("node_modules")
                        .join(dep)
                )
                .arg(&modules)
                .status()?
                .success(),
            "missing project dependency"
        );
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    let url = format!("http://127.0.0.1:{port}");
    let spec = serde_json::json!({
        "url":url, "video":true, "browserCache":true,
        "start":format!("exec node -e \"require('http').createServer((q,r)=>{{r.setHeader('Content-Type','text/html');r.end('<main>Ready</main>')}}).listen({port},'127.0.0.1')\""),
        "ready":format!("curl -fsS {url}"),
        "steps":[{"action":"expect","selector":"main","value":"Ready"}]
    });
    let command = format!("/ui-probe {spec}");
    let run = crate::activity::Activity::web(false);
    let answer = async {
        let prompt = run.approval().context("Missing approval")?;
        run.decide(prompt["id"].as_str().unwrap(), true)
    };
    let (grant, decision) = tokio::join!(biased;run.clone().scope(approve(&command)),answer);
    let grant = grant?;
    decision?;
    let (status, log) = crate::activity::CURRENT.sync_scope(run.clone(), || {
        crate::harness::execute_granted(
            &command,
            cwd,
            &scratch,
            Some(std::time::Duration::from_secs(40)),
            None,
            grant,
        )
    })?;
    ensure!(
        status.success() && log.contains("PASS 1 browser assertions"),
        "Browser test failed: {log}"
    );
    let private = tempfile::tempdir()?;
    let owner = crate::workspace::Workspace {
        address: "test".into(),
        dir: private.path().into(),
    };
    let videos = crate::album::save_recordings(owner.clone(), &run).await?;
    assert_eq!(videos.len(), 1);
    let mut headers = axum::http::HeaderMap::new();
    headers.insert("range", "bytes=4-7".parse()?);
    let resp = crate::album::download(owner.dir, videos[0]["id"].as_str().unwrap().into(), headers)
        .await?;
    assert_eq!(resp.status(), 206);
    assert_eq!(resp.headers()["content-type"], "video/mp4");
    assert_eq!(
        axum::body::to_bytes(resp.into_body(), 4).await?.as_ref(),
        b"ftyp"
    );
    let video = std::fs::read_dir(root.path())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "mp4"))
        .context("Missing MP4")?;
    ensure!(video.metadata()?.len() > 512, "empty video");
    ensure!(
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-xerror", "-i"])
            .arg(video)
            .args(["-f", "null", "-"])
            .status()?
            .success(),
        "invalid MP4"
    );
    let (status, _) = crate::harness::agent_execute(
        "test -z \"$PLAYWRIGHT_BROWSERS_PATH\"",
        cwd,
        &scratch,
        None,
    )?;
    assert!(status.success());
    Ok(())
}
