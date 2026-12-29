// Evidence for full-stack web builds. A model's final answer alone isn't proof.
#[derive(Default)]
pub struct WebCheck {
    pub required: bool,
    pub offline_ssh: bool,
    pub served: bool,
    pub browser: bool,
    pub gaps: usize,
}
pub const GUIDE: &str = "For this web app verify the FINAL running HTML page, not just /health. Axum: return Html<String> (String serves plain text), use a compatible router version, test SQL with actual rows. Write meaningful repeatable tests, never placeholders. Prefer /ui-probe with interaction and visible assertion if available. Otherwise verify via HTTP: print the real Content-Type: text/html header (curl -fsS -D - ...), check form controls, exercise an actual submission and check persisted results. Use a temporary database. Use set -euo pipefail. Check /server logs separately on empty responses. Report any missing browser coverage.";
impl WebCheck {
    pub fn guide(&self) -> &'static str {
        if self.offline_ssh {
            "This SSH sandbox has no network, including loopback, and a fresh HOME on each command. Do not fetch dependencies, launch a listener for tests, use curl, or run a browser here. For new Rust projects use std only unless dependencies are already vendored. For SQLite use the installed sqlite3 CLI with safe binding or link system libsqlite3 directly. Keep the actual runnable server. For each test run use a unique SQLite file in the project (Python uuid.uuid4().hex), never delete or clean up test files. Test its real HTTP handler without sockets, e.g. a --stdio mode using the identical request handler and a make test script piping GET and POST requests through it. Print the actual response Content-Type: text/html header, assert rendered controls, submission and persisted rows. Use cargo test --offline or rustc. Report offline coverage honestly, never claim browser or live HTTP validation."
        } else {
            GUIDE
        }
    }
    pub fn new(goal: &str) -> Self {
        let frontend = ["frontend", "front-end", "front end", "프론트"]
            .iter()
            .any(|w| goal.contains(w));
        let backend = ["backend", "back-end", "back end", "백엔드"]
            .iter()
            .any(|w| goal.contains(w));
        let required = (frontend && backend
            || ["full stack", "full-stack", "web app", "웹앱", "웹 앱"]
                .iter()
                .any(|w| goal.contains(w)))
            && ![
                "native app",
                "tauri",
                "desktop app",
                "no tests",
                "do not test",
                "do not start",
                "do not execute",
                "code only",
                "코드만",
                "실행 없이",
                "do not run",
                "don't run",
                "skip tests",
                "테스트 없이",
                "실행하지",
            ]
            .iter()
            .any(|w| goal.contains(w));
        Self {
            required,
            ..Default::default()
        }
    }
    pub fn observe(&mut self, phase: &str, cmd: &str, success: bool, output: &str) {
        if !self.required {
            return;
        }
        if matches!(phase, "edit" | "artwork") {
            self.served = false;
            self.browser = false;
        }
        if !matches!(phase, "verify" | "playtest") {
            return;
        }
        if !success {
            self.served = false;
            self.browser = false;
            return;
        }
        if cmd.trim_start().starts_with("/ui-probe ")
            && output.lines().any(|line| {
                line.strip_prefix("PASS ")
                    .and_then(|s| s.strip_suffix(" browser assertions"))
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n > 0)
            })
        {
            self.browser = true;
            self.served = true;
        }
        if (self.offline_ssh
            && (cmd.contains("--stdio") || cmd.contains("cargo test") || cmd.contains("./"))
            || cmd.contains("curl ")
            || cmd.contains("http://")
            || cmd.contains("make test")
            || cmd.contains("python"))
            && output.lines().any(|line| {
                line.split_once(':').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("content-type")
                        && value
                            .split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .eq_ignore_ascii_case("text/html")
                })
            })
        {
            self.served = true;
        }
    }
}
#[test]
fn quiz_requires_html_after_last_edit() {
    let mut w = WebCheck::new("write backend frontend for quiz in rust\nuse sqlite");
    assert!(w.required);
    for out in [
        "ok",
        "test placeholder ... ok",
        "Content-Type: text/plain",
        "Content-Type: text/htmlfake",
    ] {
        w.observe("verify", "curl http://localhost/", true, out);
        assert!(!w.served);
    }
    w.observe(
        "verify",
        "curl -i localhost",
        true,
        "content-type: Text/HTML; charset=utf-8\r\n",
    );
    assert!(w.served && !w.browser);
    w.observe("edit", "patch", true, "");
    assert!(!w.served);
    w.observe("verify", "/ui-probe {}", true, "PASS 0 browser assertions");
    assert!(!w.browser);
    w.observe("verify", "/ui-probe {}", true, "PASS 3 browser assertions");
    assert!(w.browser);
    assert!(!WebCheck::new("write a cli").required);
}

#[test]
fn glimmer_web_verification_nudges_and_advice() -> anyhow::Result<()> {
    let mut task =
        crate::task::Task::new("write backend frontend for quiz in rust use sqlite", &[]);
    task.command("cat >main.rs <<'EOF'\nfn main(){}\nEOF")?;
    task.result("1", "edit", true, "", false);
    task.command("cargo test")?;
    task.result("2", "verify", true, "test tests::placeholder ... ok", false);
    assert!(!task.has_verification());
    task.command("make test")?;
    task.result("3", "verify", true, "test tests::scoring ... ok", false);
    assert!(task.progress().contains("Content-Type"));
    assert!(task.advice_reason().is_none());
    task.web.gaps = 2;
    assert!(task.advice_reason().is_some());
    task.command("curl -fsS -D - http://localhost/")?;
    task.result("4", "verify", true, "Content-Type: text/html", false);
    assert!(task.web.served);
    assert!(task.advice_reason().is_none());
    Ok(())
}

#[test]
fn ssh_web_uses_real_handler_without_sockets() {
    let mut w = WebCheck::new("write backend frontend for quiz in rust use sqlite");
    w.offline_ssh = true;
    assert!(w.guide().contains("no network"));
    w.observe(
        "verify",
        "./quiz --stdio",
        true,
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain",
    );
    assert!(!w.served);
    w.observe(
        "verify",
        "./quiz --stdio",
        true,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n",
    );
    assert!(w.served && !w.browser);
    w.observe("verify", "make test", false, "Content-Type: text/html");
    assert!(!w.served);
}
