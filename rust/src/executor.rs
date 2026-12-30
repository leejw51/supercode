//! Project I/O boundary. Controller paths must never be used to inspect a worker.
use crate::{harness, project, vibe};
use anyhow::Result;

#[derive(Clone, Copy)]
pub(crate) struct Capabilities {
    pub host_files: bool,
    pub network: bool,
    pub managed_server: bool,
}
impl Capabilities {
    pub const HOST: Self = Self {
        host_files: true,
        network: true,
        managed_server: true,
    };
    pub const ISOLATED: Self = Self {
        host_files: false,
        network: false,
        managed_server: false,
    };
}

pub(crate) enum Workspace<'a, 'b> {
    Host(String),
    Ssh(&'a mut vibe::RemoteShell<'b>),
}

impl<'a, 'b> Workspace<'a, 'b> {
    pub fn host(session: &crate::store::Session) -> Self {
        Self::Host(session.library.cwd.clone())
    }
    pub fn slot(&self) -> Option<u64> {
        match self {
            Self::Host(_) => None,
            Self::Ssh(s) => Some(s.slot()),
        }
    }
    pub fn interaction(&self) -> Option<(crate::activity::Run, Option<usize>)> {
        match self {
            Self::Host(_) => crate::activity::CURRENT
                .try_with(|run| (run.clone(), crate::activity::worker_number()))
                .ok(),
            Self::Ssh(s) => Some(s.questions()),
        }
    }
    pub fn batch_advisor(&self) -> Option<(&crate::advisor::BatchAdvice, &str)> {
        match self {
            Self::Host(_) => None,
            Self::Ssh(s) => Some(s.advisor()),
        }
    }
    pub fn authority<'c>(&'c self, prompt: &'c str) -> &'c str {
        match self {
            Self::Host(_) => prompt,
            Self::Ssh(s) => s.advisor().1,
        }
    }
    pub async fn approve_folder(&self, message: &str) -> Result<()> {
        match self {
            Self::Host(_) => crate::activity::approve_folder(message).await,
            Self::Ssh(s) => s.approve_folder(message).await,
        }
    }
    pub fn thinking(&self) -> Result<()> {
        if let Self::Ssh(s) = self {
            s.thinking()?;
        }
        Ok(())
    }
    pub fn finish(&mut self, task: &crate::task::Task) {
        if let Self::Ssh(s) = self {
            s.completed = !task.blocked;
            s.verified = task.has_verification();
        }
    }
    pub fn capabilities(&self) -> Capabilities {
        match self {
            Self::Host(_) => Capabilities::HOST,
            Self::Ssh(_) => Capabilities::ISOLATED,
        }
    }
    pub async fn missing_launcher(&self, request: &str) -> Result<bool> {
        match self {
            Self::Ssh(shell) => shell.missing_launcher(request).await,
            Self::Host(root) => Ok(project::missing_launcher(root.as_ref(), request)),
        }
    }
    pub async fn cargo_manifest(&self) -> Result<bool> {
        match self {
            Self::Ssh(shell) => shell.cargo_manifest().await,
            Self::Host(root) => Ok(std::path::Path::new(root).join("Cargo.toml").is_file()),
        }
    }
    pub fn empty(&self) -> bool {
        match self {
            Self::Host(root) => std::fs::read_dir(root).is_ok_and(|mut d| d.next().is_none()),
            Self::Ssh(shell) => shell.initially_empty(),
        }
    }
    pub async fn launchers(&self) -> Result<String> {
        use crate::program::LAUNCHERS;
        match self {
            Self::Ssh(shell) => shell.discover(LAUNCHERS).await,
            Self::Host(root) => {
                let scratch = tempfile::tempdir()?;
                let (status, text) = harness::agent_execute(
                    LAUNCHERS,
                    root,
                    &scratch,
                    Some(std::time::Duration::from_secs(10)),
                )?;
                Ok(if status.success() {
                    text
                } else {
                    String::new()
                })
            }
        }
    }
    pub async fn context(&self, prompt: &str) -> Result<(String, String)> {
        match self {
            Self::Ssh(shell) => {
                let mut guidance = shell.project_guidance().await?;
                if let Some(cmd) = vibe::profiles::read_command(prompt)? {
                    guidance.push_str(&shell.snapshot(&cmd).await?);
                }
                guidance.push('\n');
                guidance.push_str(&shell.context());
                let snapshot = match project::snapshot_command(prompt) {
                    Some(cmd) => shell.snapshot(cmd).await?,
                    None => String::new(),
                };
                Ok((snapshot, guidance))
            }
            Self::Host(root) => {
                let mut guidance = project::instructions(root.as_ref())?;
                guidance.push_str(&project::selected(root.as_ref(), prompt)?);
                Ok((project::snapshot(prompt, root)?, guidance))
            }
        }
    }
}

pub(crate) struct Bash<'a> {
    pub command: &'a str,
    pub phase: &'a str,
    pub seconds: u64,
    pub extra: Option<&'a str>,
    pub scratch: &'a tempfile::TempDir,
    pub hooks: &'a crate::hooks::Hooks,
    pub id: &'a str,
}

pub(crate) struct Output {
    pub status: Option<i32>,
    pub description: String,
    pub text: String,
    pub bash_ms: u128,
    pub host_edit: bool,
}

impl Bash<'_> {
    pub async fn execute(
        self,
        session: &mut crate::store::Session,
        executor: &mut Workspace<'_, '_>,
    ) -> Result<Output> {
        use anyhow::ensure;
        let Self {
            command,
            phase,
            seconds,
            extra,
            scratch,
            hooks,
            id,
        } = self;
        if let Workspace::Ssh(shell) = executor {
            let clock = std::time::Instant::now();
            let (code, text) = shell.run(phase, command, seconds, extra).await?;
            return Ok(Output {
                status: Some(code),
                description: format!("exit status: {code}"),
                text,
                bash_ms: clock.elapsed().as_millis(),
                host_edit: false,
            });
        }
        let cwd = session.library.cwd.as_str();
        let edit = matches!(phase, "edit" | "artwork");
        let paths = if edit && extra.is_none() {
            crate::code_preview::PathWatch::start(cwd, command)
        } else {
            None
        };
        let watch = if edit && extra.is_none() {
            crate::code_preview::Watch::start(cwd, command)
        } else {
            None
        };
        let progress = crate::code_preview::begin(phase, command);
        let clock = std::time::Instant::now();
        #[cfg(target_os = "macos")]
        let launch = if extra.is_none() && !edit && crate::pty::Server::launcher(command) {
            Some(session.server.foreground(cwd, command, seconds))
        } else {
            None
        };
        #[cfg(not(target_os = "macos"))]
        let launch: Option<Result<(i32, String)>> = None;
        let (status, description, text) = if let Some(result) = launch {
            match result {
                Ok((code, text)) => (
                    Some(code),
                    if session.server.active() {
                        "Server control".into()
                    } else {
                        format!("exit status: {code}")
                    },
                    text,
                ),
                Err(err) => (Some(1), "Launch failed".into(), err.to_string()),
            }
        } else if crate::pty::Server::matches(command) {
            ensure!(extra.is_none(), "Server must stay in the project");
            match session.server.handle(cwd, command).await {
                Ok(text) => (Some(0), "Server control".to_owned(), text),
                Err(err) => (Some(1), "Server control failed".to_owned(), err.to_string()),
            }
        } else {
            if edit
                && let Some(cmd) = &hooks.before
                && !crate::hooks::run(cmd, "before", cwd, id).await?
            {
                anyhow::bail!("Before-edit hook failed. The requested edit was skipped.");
            }
            let browser = crate::probe::approve(command).await?;
            let (exit, text) = harness::execute_granted(
                command,
                cwd,
                scratch,
                Some(std::time::Duration::from_secs(seconds)),
                extra,
                browser,
            )?;
            (exit.code(), exit.to_string(), text)
        };
        let bash_ms = clock.elapsed().as_millis();
        if let Some(paths) = paths {
            paths.finish(progress.as_ref(), status == Some(0));
        }
        if let Some(watch) = watch {
            watch.finish(progress.as_ref());
        }
        if let Some(step) = progress {
            if status == Some(0) && extra.is_none() && crate::code_preview::enabled() {
                step.preview_read(cwd, &text);
            }
            step.finish_output(status == Some(0), &text);
        }
        Ok(Output {
            status,
            description,
            text,
            bash_ms,
            host_edit: edit,
        })
    }
}
