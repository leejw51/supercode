// A turn has its own cancellation token. Never use the process-wide shutdown
// token to cancel one workspace while other sessions are running.
use anyhow::{Result, bail};
use std::sync::{Arc, Mutex, Weak};
use tokio_util::sync::CancellationToken;

pub struct Activity {
    pub stop: CancellationToken,
    label: Mutex<String>,
    recent: Mutex<std::collections::VecDeque<String>>,
    usage: Mutex<Vec<String>>,
    pub inbox: Mutex<Option<crate::journal::Inbox>>,
    foreground: bool,
    ask_bash: bool,
    pending: Mutex<Option<Approval>>,
    workers: Mutex<std::collections::BTreeMap<usize, (String, CancellationToken)>>,
    sequence: tokio::sync::Mutex<()>,
}
pub type Run = Arc<Activity>;
tokio::task_local! {pub static CURRENT: Run;}
static FOREGROUND: Mutex<Weak<Activity>> = Mutex::new(Weak::new());

impl Activity {
    pub fn new(foreground: bool) -> Run {
        Self::build(foreground, false)
    }
    pub fn web(ask: bool) -> Run {
        Self::build(false, ask)
    }
    fn build(foreground: bool, ask_bash: bool) -> Run {
        let run = Arc::new(Self {
            ask_bash,
            pending: Mutex::default(),
            workers: Mutex::default(),
            sequence: tokio::sync::Mutex::new(()),
            stop: crate::STOP.child_token(),
            label: Mutex::new("Starting".into()),
            recent: Mutex::default(),
            usage: Mutex::default(),
            inbox: Mutex::default(),
            foreground,
        });
        if foreground {
            *FOREGROUND.lock().unwrap() = Arc::downgrade(&run);
        }
        run
    }
    pub fn label(&self) -> String {
        self.label.lock().unwrap().clone()
    }
    pub fn recent(&self) -> Vec<String> {
        self.recent.lock().unwrap().iter().cloned().collect()
    }
    pub fn usage(&self) -> String {
        self.usage.lock().unwrap().join("\n")
    }
    pub fn report_usage(&self, line: &str) {
        self.usage.lock().unwrap().push(line.to_owned());
        if self.foreground {
            crate::terminal::log(format!("  › {line}"));
        }
        self.push_recent(line.to_owned());
    }
    fn push_recent(&self, line: String) {
        let mut recent = self.recent.lock().unwrap();
        if recent.len() == 12 {
            recent.pop_front();
        }
        recent.push_back(line);
    }
    pub fn cancel(&self) {
        if !self.stop.is_cancelled() {
            self.stop.cancel();
            *self.label.lock().unwrap() = "Cancelling…".into();
            crate::audit::Event::start("cancelled").status(0);
        }
    }
    pub async fn scope<T>(
        self: Arc<Self>,
        work: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        CURRENT
            .scope(self.clone(), async {
                let result = tokio::select! {
                    biased;
                    _=self.stop.cancelled()=>bail!("Cancelled"),
                    result=work=>result,
                };
                if self.stop.is_cancelled() {
                    bail!("Cancelled");
                }
                result
            })
            .await
    }
}
pub fn interrupt() {
    if let Some(run) = FOREGROUND.lock().unwrap().upgrade() {
        run.cancel();
    } else {
        crate::STOP.cancel();
    }
}
tokio::task_local! {static WORKER: (usize,CancellationToken);}
impl Activity {
    pub fn workers(&self) -> Vec<serde_json::Value> {
        self.workers
            .lock()
            .unwrap()
            .iter()
            .map(|(number, (id, token))| {
                serde_json::json!({
                    "number":number,"id":id,"cancelling":token.is_cancelled()
                })
            })
            .collect()
    }
    pub fn cancel_worker(&self, id: &str) -> Result<()> {
        let workers = self.workers.lock().unwrap();
        let Some((_, token)) = workers.values().find(|(key, _)| key == id) else {
            bail!("Worker no longer active")
        };
        token.cancel();
        Ok(())
    }
}

pub async fn worker<T>(
    number: usize,
    work: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    let Ok(run) = CURRENT.try_with(Arc::clone) else {
        return work.await;
    };
    let stop = run.stop.child_token();
    let id = format!("{:032x}", rand::random::<u128>());
    run.workers
        .lock()
        .unwrap()
        .insert(number, (id, stop.clone()));
    let result = WORKER
        .scope((number, stop.clone()), async {
            tokio::select! {
                biased;
                _=stop.cancelled()=>Err(anyhow::anyhow!("Worker cancelled")),
                result=work=>result,
            }
        })
        .await;
    run.workers.lock().unwrap().remove(&number);
    let mut pending = run.pending.lock().unwrap();
    if pending.as_ref().is_some_and(|p| p.worker == Some(number)) {
        pending.take();
    }
    anyhow::ensure!(!stop.is_cancelled(), "Worker cancelled");
    result
}

pub fn cancelled() -> bool {
    if WORKER
        .try_with(|(_, stop)| stop.is_cancelled())
        .unwrap_or(false)
    {
        return true;
    }

    CURRENT
        .try_with(|a| a.stop.is_cancelled())
        .unwrap_or_else(|_| crate::STOP.is_cancelled())
}
pub fn show(label: impl Into<String>) {
    let label = label.into();
    let _ = CURRENT.try_with(|a| {
        if a.stop.is_cancelled() {
            return;
        }
        if a.foreground && std::io::IsTerminal::is_terminal(&std::io::stderr()) {
            crate::terminal::log(format!("  › {label}"));
        }
        if label.starts_with('#') || label.starts_with("🔎") || label.starts_with("🛠") {
            a.push_recent(label.clone());
        }
        *a.label.lock().unwrap() = label;
    });
}

// Frequent output changes update the in-place label without flooding terminal history.
pub fn preview(prefix: &str, text: &str) {
    let _ = CURRENT.try_with(|a| {
        if a.stop.is_cancelled() {
            return;
        }
        let line: String = text
            .trim()
            .lines()
            .last()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(140)
            .collect();
        if !line.is_empty() {
            *a.label.lock().unwrap() = format!("{prefix} · {line}");
        }
    });
}

// Only model-generated Bash in web/desktop turns uses this optional gate.
// Parallel writers share one prompt slot. A decision expires with the turn.
struct Approval {
    worker: Option<usize>,
    id: String,
    command: String,
    reply: tokio::sync::oneshot::Sender<bool>,
}
impl Activity {
    pub fn approval(&self) -> Option<serde_json::Value> {
        self.pending
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| serde_json::json!({"id":p.id,"command":p.command,"worker":p.worker}))
    }
    pub fn decide(&self, id: &str, allow: bool) -> Result<()> {
        let mut slot = self.pending.lock().unwrap();
        anyhow::ensure!(
            !self.stop.is_cancelled() && slot.as_ref().is_some_and(|p| p.id == id),
            "Approval expired"
        );
        slot.take()
            .unwrap()
            .reply
            .send(allow)
            .map_err(|_| anyhow::anyhow!("Approval expired"))
    }
    async fn ask(&self, command: &str) -> Result<()> {
        let _guard = self.sequence.lock().await;
        anyhow::ensure!(!self.stop.is_cancelled(), "Cancelled");
        let id = format!("{:032x}", rand::random::<u128>());
        let (reply, rx) = tokio::sync::oneshot::channel();
        crate::journal::record("approval_requested", serde_json::json!(id))?;
        *self.pending.lock().unwrap() = Some(Approval {
            worker: WORKER.try_with(|(n, _)| *n).ok(),
            id: id.clone(),
            command: command.to_owned(),
            reply,
        });
        show("Waiting for Bash approval");
        let approved = tokio::select! {
            _=self.stop.cancelled()=>false,
            response=tokio::time::timeout(std::time::Duration::from_secs(300),rx)=>matches!(response,Ok(Ok(true))),
        };
        self.pending.lock().unwrap().take();
        crate::journal::record(
            "approval_result",
            serde_json::json!({"id":id,"approved":approved}),
        )?;
        anyhow::ensure!(
            approved && !self.stop.is_cancelled(),
            "Bash approval declined or expired. Task paused."
        );
        Ok(())
    }
}

pub async fn approve_web_command(command: &str) -> Result<()> {
    if let Ok(run) = CURRENT.try_with(Arc::clone)
        && run.ask_bash
    {
        run.ask(command).await?;
    }
    Ok(())
}
#[tokio::test]
async fn web_approval_is_scoped_and_single_use() -> Result<()> {
    let run = Activity::web(true);
    let other = Activity::web(true);
    for allow in [true, false] {
        let decide = async {
            let prompt = run.approval().unwrap();
            assert_eq!(prompt["command"], "make test");
            let id = prompt["id"].as_str().unwrap();
            assert!(other.decide(id, true).is_err());
            assert!(run.decide("stale", true).is_err());
            run.decide(id, allow).unwrap();
            assert!(run.decide(id, true).is_err());
        };
        let (out, ()) =
            tokio::join!(biased; run.clone().scope(approve_web_command("make test")),decide);
        assert_eq!(out.is_ok(), allow);
    }
    let (out, ()) = tokio::join!(biased;run.ask("exit"),async{run.cancel()});
    assert!(out.is_err() && run.approval().is_none());
    Ok(())
}
