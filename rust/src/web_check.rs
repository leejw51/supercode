// Evidence for full-stack web builds. A model's final answer alone isn't proof.
#[derive(Default)]
pub struct WebCheck {
    pub required: bool,
    pub offline: bool,
    pub served: bool,
    pub browser: bool,
    pub gaps: usize,
}
const FORMS: &str = "For repeated form fields use a distinct radio group per independent question and parse those same fields on the server. Verify simultaneous selections from actual rendered controls before submission. Test correct and incorrect inputs. Use real tests, no placeholder assertions.";
const GUIDE: &str = "Verify the final HTML page and submission, including actual persisted data. Use meaningful tests. Prefer a browser with interaction and a visible assertion if available. Otherwise print the actual GET response Content-Type: text/html and exercise POST. Keep test databases and files in fresh relative paths in the project. For custom HTTP servers, test split reads and read all Content-Length bytes before processing. Report precisely which checks ran.";
impl WebCheck {
    pub fn form_guidance(&self) -> &'static str {
        FORMS
    }
    pub fn verification_hint(&self) -> &'static str {
        if self.offline {
            "No network. Print the GET handler's actual Content-Type: text/html on its own line in the existing test. Run with uncaptured output. Check controls, POST and stored data without a listener."
        } else {
            "Verify the running page with browser assertions or print the real Content-Type: text/html header via curl -fsS -D - and check controls, POST and stored data."
        }
    }
    pub fn guide(&self) -> String {
        let transport = if self.offline {
            "This environment has no network, even loopback. Exercise the same HTTP handler in process with GET and POST using a memory stream, without sockets or stdin. Use installed tools and offline dependencies. For Rust use cargo test --offline -- --nocapture."
        } else {
            "Use /ui-probe if available or a bounded HTTP request such as curl -fsS -D - against the running app."
        };
        format!("{GUIDE} {transport}")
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
        if (self.offline
            && (cmd.contains("--stdio") || cmd.contains("cargo test") || cmd.contains("./"))
            || cmd.contains("curl ")
            || cmd.contains("http://")
            || cmd.contains("make test")
            || cmd.contains("python"))
            && output.lines().any(|line| {
                // Offline handler tests often identify the request before the header.
                let line = if self.offline {
                    line.trim().strip_prefix("GET / ").unwrap_or(line)
                } else {
                    line
                };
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
    w.offline = true;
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

#[test]
fn offline_handler_header_with_request_prefix() {
    let mut check = WebCheck::new("build a web app");
    let cmd = "cargo test --offline -- --nocapture";
    let log =
        "running 1 test\nGET / Content-Type: text/html\ntest browse_create_submit_persist ... ok";
    check.observe("verify", cmd, true, log);
    assert!(!check.served);
    check.offline = true;
    check.observe("verify", cmd, false, log);
    assert!(!check.served);
    check.observe("verify", cmd, true, "GET / Content-Type: text/plain");
    assert!(!check.served);
    check.observe("verify", cmd, true, log);
    assert!(check.served && !check.browser);
    check.observe("edit", "patch", true, "");
    assert!(!check.served);
}
