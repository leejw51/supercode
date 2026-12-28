// Private Git trees for reversible edits. See web/AGENT-LICENSE.txt.
// The project index and refs are never targets of a snapshot operation.
use crate::store::Session;
use anyhow::{Context, Result, ensure};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct Repo {
    cwd: PathBuf,
    dir: PathBuf,
    index: tempfile::TempDir,
}

fn git(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.fsmonitor=false", "-c", "core.autocrlf=false"]);
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        cmd.env("SystemRoot", root);
    }
    cmd
}

fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let result = cmd.stdin(Stdio::null()).output()?;
    ensure!(result.status.success(), "Git checkpoint command failed");
    Ok(result.stdout)
}

impl Repo {
    pub fn open(session: &Session) -> Result<Option<Self>> {
        let cwd = Path::new(&session.library.cwd);
        if !cwd
            .join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
        {
            return Ok(None);
        }
        let canonical = cwd.canonicalize()?;
        let cwd = canonical.as_path();
        let base = Path::new(session.library.db.path().context("missing database")?)
            .parent()
            .context("missing database folder")?;
        let dir = base.join("checkpoints").join(session.id.to_string());
        ensure!(!dir.starts_with(cwd), "checkpoint storage inside project");
        crate::platform::private_dir(&dir)?;
        if !dir.join("HEAD").exists() {
            output(git(&dir).args(["init", "--bare", "--quiet", "--template="]))?;
        }
        Ok(Some(Self {
            cwd: cwd.into(),
            dir,
            index: tempfile::tempdir()?,
        }))
    }
    fn cmd(&self) -> Command {
        let mut cmd = git(&self.cwd);
        cmd.env("GIT_DIR", &self.dir)
            .env("GIT_WORK_TREE", &self.cwd)
            .env("GIT_INDEX_FILE", self.index.path().join("index"));
        cmd
    }
    pub fn capture(&self) -> Result<String> {
        // Ask the working repository only for names. Exclude ignored files,
        // nested repositories, special files and common credential names.
        let names = output(git(&self.cwd).args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            ".",
        ]))?;
        let mut paths = Vec::new();
        let mut total = 0;
        for raw in names.split(|&b| b == 0).filter(|p| !p.is_empty()) {
            let name = std::str::from_utf8(raw)?;
            if excluded(name) {
                continue;
            }
            let path = self.cwd.join(name);
            let Ok(metadata) = path.symlink_metadata() else {
                continue;
            };
            if !metadata.is_file()
                || metadata.len() > 8 * 1024 * 1024
                || path.canonicalize()? != path
            {
                continue;
            }
            total += metadata.len();
            ensure!(total <= 128 * 1024 * 1024, "checkpoint exceeds 128 MiB");
            paths.extend_from_slice(raw);
            paths.push(0);
        }
        output(self.cmd().args(["read-tree", "--empty"]))?;
        let mut child = self
            .cmd()
            .args(["update-index", "--add", "-z", "--stdin"])
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let written = child.stdin.take().unwrap().write_all(&paths);
        let status = child.wait()?;
        written?;
        ensure!(status.success(), "checkpoint index failed");
        Ok(String::from_utf8(output(self.cmd().arg("write-tree"))?)?
            .trim()
            .to_owned())
    }
    fn preview_diff(&self, before: &str, after: &str) -> Result<()> {
        use std::io::Read;
        let mut child = self
            .cmd()
            .args([
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-renames",
                "--unified=2",
                before,
                after,
                "--",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut buf = Vec::new();
        let result = child
            .stdout
            .take()
            .unwrap()
            .take(32769)
            .read_to_end(&mut buf);
        if child.wait()?.success() && result.is_ok() && buf.len() <= 32768 {
            crate::code_preview::publish_diff(String::from_utf8(buf)?);
        }
        Ok(())
    }
    pub fn save(&self, s: &Session, before: &str) -> Result<()> {
        let after = self.capture()?;
        if before == after {
            return Ok(());
        }
        let id = uuid::Uuid::from_u128(rand::random());
        for (side, hash) in [("before", before), ("after", &after)] {
            output(
                self.cmd()
                    .args(["update-ref", &format!("refs/tasks/{id}/{side}"), hash]),
            )?;
        }
        s.library.db.execute("INSERT INTO agent_progress(session,cwd,goal,kind,detail) SELECT session,cwd,goal,'git',?3 FROM agent_progress WHERE session=?1 AND cwd=?2 ORDER BY id DESC LIMIT 1",rusqlite::params![s.id,s.library.cwd,id.to_string()])?;
        if crate::code_preview::enabled() {
            let _ = self.preview_diff(before, &after);
        }
        crate::activity::show(format!("💾 Saved checkpoint {id}"));
        Ok(())
    }
}

#[cfg(test)]
pub fn local(s: &Session, input: &str) -> Option<Result<String>> {
    local_for(s, input, "test")
}

pub fn local_for(s: &Session, input: &str, model: &str) -> Option<Result<String>> {
    match input.trim() {
        cmd @ ("/goal" | "/goal status" | "/goal clear" | "/goal pause") => {
            Some(crate::journal::goal_command(s, cmd))
        }
        cmd if cmd == "/file" || cmd.starts_with("/file ") => Some((|| {
            let v: serde_json::Value = serde_json::from_str(cmd[5..].trim())?;
            Ok(crate::edit::apply(Path::new(&s.library.cwd), &v)?.to_string())
        })()),
        cmd if cmd == "/hook" || cmd.starts_with("/hook ") => {
            Some(crate::hooks::configure(s, &cmd[5..]))
        }
        "/todo" | "/progress" => Some(crate::journal::progress(s)),
        "/checkpoints" => Some(restore(s, input.trim())),
        cmd if matches!(
            cmd.split_whitespace().next(),
            Some(
                "/drafts"
                    | "/draft"
                    | "/recover"
                    | "/undo"
                    | "/redo"
                    | "/checkpoint-diff"
                    | "/proposal"
                    | "/apply"
                    | "/proposals"
            )
        ) =>
        {
            Some(restore(s, cmd))
        }
        _ => crate::inspect::command(s, input, model),
    }
}

fn restore(s: &Session, action: &str) -> Result<String> {
    let proposal = matches!(
        action.split_whitespace().next(),
        Some("/proposal" | "/apply" | "/proposals")
    );
    let draft = matches!(
        action.split_whitespace().next(),
        Some("/draft" | "/drafts" | "/recover")
    );
    let kind = if draft {
        "draft"
    } else if proposal {
        "proposal"
    } else {
        "git"
    };
    let mut query=s.library.db.prepare("SELECT detail FROM agent_progress WHERE session=? AND cwd=? AND kind=? ORDER BY id DESC LIMIT 10")?;
    let ids = query
        .query_map(rusqlite::params![s.id, s.library.cwd, kind], |r| {
            r.get::<_, String>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(id) = ids.first() else {
        if draft {
            return Ok("No unfinished drafts in this session.".into());
        }
        return Ok("No Git checkpoints in this session.".into());
    };
    if matches!(action, "/checkpoints" | "/proposals" | "/drafts") {
        return Ok(format!("Latest first\n{}", ids.join("\n")));
    }
    let repo = Repo::open(s)?.context("Open the original Git project root")?;
    let (action, args) = action
        .split_once(char::is_whitespace)
        .unwrap_or((action, ""));
    let args = args.trim();
    ensure!(!proposal || !args.is_empty(), "Specify a proposal ID");
    ensure!(!draft || !args.is_empty(), "Specify a draft ID");
    let (selected, rest) = if args.is_empty() {
        (id.as_str(), "")
    } else {
        args.split_once(char::is_whitespace).unwrap_or((args, ""))
    };
    let path = if rest.trim().is_empty() {
        None
    } else {
        Some(crate::edit::relative(rest.trim())?)
    };
    if !ids.iter().any(|s| s == selected) {
        let owned:bool=s.library.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_progress WHERE session=? AND cwd=? AND kind=? AND detail=?)",
            rusqlite::params![s.id,s.library.cwd,kind,selected],|r|r.get(0))?;
        ensure!(owned, "Unknown ID for this session and folder");
    }
    let id = uuid::Uuid::parse_str(selected)?;
    let read = |side: &str| -> Result<String> {
        Ok(String::from_utf8(output(repo.cmd().args([
            "rev-parse",
            "--verify",
            &format!("refs/tasks/{id}/{side}"),
        ]))?)?
        .trim()
        .to_owned())
    };
    let (from, to) = if action == "/undo" {
        (read("after")?, read("before")?)
    } else {
        (read("before")?, read("after")?)
    };
    let diff = |a: &str, b: &str, preview: bool| -> Result<Vec<u8>> {
        let mut cmd = repo.cmd();
        cmd.args([
            "--literal-pathspecs",
            "diff",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
        ]);
        if !preview {
            cmd.arg("--binary");
        }
        cmd.args([a, b, "--"]);
        if let Some(path) = path {
            cmd.arg(path);
        }
        output(&mut cmd)
    };
    if matches!(action, "/checkpoint-diff" | "/proposal" | "/draft") {
        let data = diff(&from, &to, true)?;
        ensure!(
            data.len() <= 1024 * 1024,
            "Diff exceeds 1 MiB. Specify one file."
        );
        return Ok(String::from_utf8_lossy(&data).into_owned());
    }
    let current = repo.capture()?;
    ensure!(
        current == from
            || (path.is_some() && diff(&current, &from, false)?.is_empty())
            || (path.is_none() && {
                let paths = |a: &str, b: &str| -> Result<std::collections::BTreeSet<Vec<u8>>> {
                    Ok(output(repo.cmd().args([
                        "diff",
                        "--no-renames",
                        "--name-only",
                        "-z",
                        a,
                        b,
                        "--",
                    ]))?
                    .split(|b| *b == 0)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_vec())
                    .collect())
                };
                let changes = paths(&from, &to)?;
                let local = paths(&from, &current)?;
                let conflicts: Vec<_> = changes
                    .intersection(&local)
                    .take(10)
                    .map(|p| format!("{:?}", String::from_utf8_lossy(p)))
                    .collect();
                ensure!(
                    conflicts.is_empty(),
                    "Overlapping edits in {}. No files restored.",
                    conflicts.join(", ")
                );
                true
            }),
        "Files differ from the checkpoint. No files restored."
    );
    let patch = diff(&from, &to, false)?;
    ensure!(!patch.is_empty(), "No changes selected");
    let watch = if crate::code_preview::enabled() {
        let mut names = repo.cmd();
        names.args([
            "--literal-pathspecs",
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            &from,
            &to,
            "--",
        ]);
        if let Some(path) = path {
            names.arg(path);
        }
        output(&mut names).ok().and_then(|bytes| {
            crate::code_preview::PathWatch::paths(
                &s.library.cwd,
                bytes
                    .split(|&b| b == 0)
                    .filter_map(|name| std::str::from_utf8(name).ok()),
            )
        })
    } else {
        None
    };
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&patch)?;
    for check in [true, false] {
        let mut apply = repo.cmd();
        apply.args(["apply", "--whitespace=nowarn"]);
        if check {
            apply.arg("--check");
        }
        output(apply.arg(file.path()))?;
    }
    if let Some(watch) = watch {
        watch.finish(None, true);
    }
    if proposal || draft {
        repo.save(s, &current)?;
    }
    Ok(format!("Restored {action} · {id}"))
}

pub(crate) fn excluded(name: &str) -> bool {
    name.to_ascii_lowercase().split('/').any(|s| {
        s.starts_with(".env")
            || s.starts_with("id_rsa")
            || s.starts_with("id_ed25519")
            || matches!(
                s,
                ".git"
                    | ".ssh"
                    | ".aws"
                    | ".supercode"
                    | "target"
                    | "node_modules"
                    | ".venv"
                    | ".npmrc"
                    | ".netrc"
            )
            || [
                "secret",
                "mnemonic",
                "private_key",
                "privatekey",
                "credentials",
                ".pem",
                ".key",
                ".p12",
            ]
            .iter()
            .any(|v| s.contains(v))
    })
}

// Workers use independent indexes and checkout directories, with only the
// filtered snapshot as input. The project index and branch never change.
pub struct Worker {
    _private: tempfile::TempDir,
    repo: Repo,
    pub session: Session,
}
impl Repo {
    pub fn worker(&self, before: &str) -> Result<Worker> {
        let private = tempfile::Builder::new()
            .prefix("supercode-job-")
            .tempdir_in(self.cwd.join(".git"))?;
        let cwd = private.path().join("project");
        std::fs::create_dir(&cwd)?;
        let repo = Repo {
            cwd: cwd.clone(),
            dir: self.dir.clone(),
            index: tempfile::tempdir()?,
        };
        output(repo.cmd().args(["read-tree", before]))?;
        output(repo.cmd().args(["checkout-index", "--all"]))?;
        output(git(&cwd).args(["init", "-q", "--template="]))?;
        let session = Session::open(
            private.path().join("state"),
            cwd.to_str().context("invalid workspace path")?,
            false,
        )?;
        Ok(Worker {
            _private: private,
            repo,
            session,
        })
    }
}

// Store only the filtered Git trees. Never execute or reopen a worker's
// scratch directory during recovery, even after an unclean shutdown.
pub struct Draft {
    pub number: usize,
    pub id: String,
    base: String,
    repo: Repo,
}
tokio::task_local! {pub static DRAFT: Draft;}

impl Worker {
    pub fn draft(&self, base: &str, number: usize) -> Result<Draft> {
        Ok(Draft {
            number,
            id: uuid::Uuid::from_u128(rand::random()).to_string(),
            base: base.to_owned(),
            repo: Repo {
                cwd: self.repo.cwd.clone(),
                dir: self.repo.dir.clone(),
                index: tempfile::tempdir()?,
            },
        })
    }
    pub fn retain(&self, before: &str, id: &str) -> Result<Option<String>> {
        self.repo.retain(before, id)
    }
}
impl Repo {
    fn retain(&self, before: &str, id: &str) -> Result<Option<String>> {
        let after = self.capture()?;
        if after == before {
            return Ok(None);
        }
        for (side, hash) in [("before", before), ("after", &after)] {
            output(
                self.cmd()
                    .args(["update-ref", &format!("refs/tasks/{id}/{side}"), hash]),
            )?;
        }
        Ok(Some(id.to_owned()))
    }
}
impl Draft {
    pub fn save(&self) -> Result<()> {
        let changed = self.repo.retain(&self.base, &self.id)?.is_some();
        crate::journal::PARENT.with(|j| j.update_draft(&self.id, changed))
    }
}
