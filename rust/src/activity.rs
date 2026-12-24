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
}
pub type Run = Arc<Activity>;
tokio::task_local! {pub static CURRENT: Run;}
static FOREGROUND: Mutex<Weak<Activity>> = Mutex::new(Weak::new());

impl Activity {
    pub fn new(foreground: bool) -> Run {
        let run = Arc::new(Self {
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
pub fn cancelled() -> bool {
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
