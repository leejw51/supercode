// Automatic requests contain only fixed diagnostic labels.
use crate::{Api, Provider, activity, journal, settings, task};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

fn decode(data: &Value) -> Value {
    let provider = data["ADVISOR_PROVIDER"].as_str().unwrap_or("openai");
    let enabled = match data.get("ADVISOR_ENABLED") {
        Some(v) => v.as_bool() == Some(true),
        None => !provider.is_empty(),
    };
    let (provider, model) = if provider.is_empty() || data.get("ADVISOR_PROVIDER").is_none() {
        ("openai", "gpt-5.4-mini")
    } else {
        (provider, data["ADVISOR_MODEL"].as_str().unwrap_or(""))
    };
    json!({"enabled":enabled,"provider":provider,"model":model})
}
pub fn config() -> Value {
    settings::read()
        .map(|data| decode(&data))
        .unwrap_or_else(|_| decode(&json!({"ADVISOR_ENABLED":false})))
}
pub fn diagnosis(output: &str) -> &'static str {
    [
        "E0382",
        "E0308",
        "E0502",
        "E0277",
        "E0599",
        "E0432",
        "E0425",
        "E0499",
        "E0061",
        "no such table",
        "UNIQUE constraint failed",
        "database is locked",
        "content-type: text/plain",
        "SyntaxError",
        "TypeError",
        "ImportError",
        "AssertionError",
        "panicked",
        "timed out",
        "permission denied",
        "command not found",
        "segmentation fault",
    ]
    .into_iter()
    .find(|s| output.contains(s))
    .unwrap_or("repeated unsuccessful tests")
}
fn brief(request: &str, reason: &'static str) -> Option<String> {
    let lower = request.to_lowercase();
    if [
        "local only",
        "local-only",
        "no cloud",
        "no paid",
        "offline",
        "do not use cloud",
        "no advisor",
        "로컬만",
        "로컬 모델만",
        "로컬로만",
        "클라우드 금지",
        "유료 금지",
        "오프라인",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return None;
    }
    let stack = [
        "rust",
        "python",
        "love2d",
        "lua",
        "javascript",
        "sqlite",
        "playwright",
        "leptos",
        "tauri",
        "bash",
        "makefile",
        "game",
    ]
    .into_iter()
    .filter(|s| lower.contains(s))
    .collect::<Vec<_>>()
    .join(", ");
    Some(format!(
        "Local coding agent stalled. Stack hints [{stack}]. Diagnostic [{reason}]. Give specific debugging steps, minimal checks and likely fixes to unblock it."
    ))
}
// A single Master goal can fan out to 64 workers. Reserve its one attempt
// before awaiting I/O so a timeout or cancellation cannot cause another charge.
#[derive(Default)]
pub(crate) struct BatchAdvice {
    used: std::sync::atomic::AtomicBool,
    active: std::sync::atomic::AtomicBool,
}
impl BatchAdvice {
    pub(crate) fn active(&self) -> bool {
        self.active.load(std::sync::atomic::Ordering::Acquire)
    }
}
struct AdvisorFlight<'a>(&'a BatchAdvice);
impl Drop for AdvisorFlight<'_> {
    fn drop(&mut self) {
        self.0
            .active
            .store(false, std::sync::atomic::Ordering::Release);
    }
}

fn automatic_brief(
    request: &str,
    reason: &'static str,
    remote: Option<(&BatchAdvice, &str)>,
) -> Option<String> {
    let text = brief(request, reason)?;
    if let Some((budget, master)) = remote {
        brief(master, reason)?;
        if budget.used.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return None;
        }
    }
    Some(text)
}

pub async fn automatic(
    request: &str,
    reason: &'static str,
    remote: Option<(&BatchAdvice, &str)>,
) -> Result<Option<String>> {
    if !allowed() || !config()["enabled"].as_bool().unwrap_or(false) {
        return Ok(None);
    }
    let Some(text) = automatic_brief(request, reason, remote) else {
        return Ok(None);
    };
    consult_inner(&text, true, remote.map(|r| r.0))
        .await
        .map(Some)
}

pub fn validate(v: &Value) -> Result<Option<(Provider, String)>> {
    let name = v["provider"].as_str().context("Missing advisor provider")?;
    if name.is_empty() {
        return Ok(None);
    }
    let provider = Provider::parse(name)?;
    ensure!(provider != Provider::Ollama, "Choose a cloud advisor");
    let model = v["model"].as_str().context("Missing advisor model")?.trim();
    ensure!(
        !model.is_empty()
            && model.len() <= 160
            && model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._:/+".contains(&c)),
        "Invalid advisor model"
    );
    Ok(Some((provider, model.to_owned())))
}

pub fn save(v: &Value, fields: &mut Value) -> Result<()> {
    let Some(v) = v.get("advisor") else {
        return Ok(());
    };
    let (name, model) = if let Some((provider, model)) = validate(v)? {
        (provider.name(), model)
    } else {
        ("", String::new())
    };
    let enabled = match v.get("enabled") {
        None => !name.is_empty(),
        Some(value) => value.as_bool().context("Invalid advisor switch")?,
    };
    ensure!(!enabled || !name.is_empty(), "Choose an advisor first");
    fields["ADVISOR_ENABLED"] = json!(enabled);
    fields["ADVISOR_PROVIDER"] = json!(name);
    fields["ADVISOR_MODEL"] = json!(model);
    Ok(())
}

fn allowed() -> bool {
    !cfg!(test)
        && std::env::var_os("CI").is_none()
        && std::env::var_os("GITHUB_ACTIONS").is_none()
        && !matches!(
            std::env::var("SUPERCODE_ADVISOR").as_deref(),
            Ok("off" | "0" | "false")
        )
}

pub(crate) fn mode(provider: Provider) -> &'static str {
    if provider != Provider::Ollama {
        return "cloud";
    }
    if !allowed() || config()["enabled"] != true {
        return "local";
    }
    "hybrid"
}

pub async fn consult(prompt: &str, auto: bool) -> Result<String> {
    consult_inner(prompt, auto, None).await
}
async fn consult_inner(prompt: &str, auto: bool, batch: Option<&BatchAdvice>) -> Result<String> {
    ensure!(allowed(), "Advisor unavailable in this environment");
    let data = settings::read()?;
    let cfg = decode(&data);
    ensure!(cfg["enabled"] == true, "Advisor disabled in Setup");
    let (p, model) = validate(&cfg)?.context("Choose an advisor in Setup → Ollama first")?;
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 8192,
        "Advisor accepts 1–8192 bytes of task text"
    );
    let api = Api {
        provider: p,
        key: if auto && p.cli().is_none() {
            Some(
                data[p.vars().0]
                    .as_str()
                    .filter(|k| !k.trim().is_empty())
                    .context("No saved advisor key")?
                    .to_owned(),
            )
        } else {
            p.credentials()?
        },
        url: p.url().to_owned(),
        h3: false,
        model,
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(std::time::Duration::from_secs(90))
            .build()?,
    };
    ask(&api, prompt, batch).await
}

async fn ask(api: &Api, prompt: &str, batch: Option<&BatchAdvice>) -> Result<String> {
    ensure!(
        journal::claim_advisor(json!({"provider":api.provider.name(),"model":api.model}))?,
        "Already consulted for this goal"
    );
    activity::show(format!(
        "💡 Consulting {} · one request",
        api.provider.name()
    ));
    let _flight = batch.map(|budget| {
        budget
            .active
            .store(true, std::sync::atomic::Ordering::Release);
        AdvisorFlight(budget)
    });
    let response=api.complete_inner(json!({
        "model":api.model,"store":false,
        "instructions":"Advise a local coding agent about this task. Give a compact implementation strategy, pitfalls and acceptance tests. Do not claim to have inspected files or run commands. No tool use. Reply in the user's language.",
        "input":[{"role":"user","content":prompt}]}),true).await?;
    let answer = response["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["type"] == "message")
        .map(task::text)
        .find(|v| !v.trim().is_empty())
        .context("Advisor returned no advice. No automatic retry.")?;
    let advice = answer.chars().take(6000).collect::<String>();
    journal::record("advisor_reply", json!(advice))?;
    Ok(advice)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_advice_is_limited_to_labels_and_respects_settings() -> Result<()> {
        let mut data = json!({});
        assert_eq!(decode(&data)["enabled"], true);
        assert_eq!(decode(&json!({"ADVISOR_PROVIDER":""}))["enabled"], false);
        for enabled in [false, true] {
            let cfg = json!({"enabled":enabled,"provider":"claude","model":"custom"});
            save(&json!({"advisor":cfg}), &mut data)?;
            assert_eq!(decode(&data), cfg);
        }
        let mut task = task::Task::new("Rust private task", &[]);
        task.result("a", "verify", false, "private message", false);
        assert!(task.advice_reason().is_none());
        task.result("b", "verify", false, "private E0382 /sensitive", false);
        let reason = task.advice_reason().unwrap();
        let text = brief("Rust private task", reason).unwrap();
        assert!(text.contains("rust") && text.contains("E0382"));
        assert!(!text.contains("private") && !text.contains("sensitive"));
        assert!(brief("local only", reason).is_none());
        assert!(brief("로컬만", reason).is_none());
        Ok(())
    }
    #[tokio::test]
    async fn four_ssh_workers_share_one_label_only_consultation() -> Result<()> {
        let (mut api, server) =
            crate::tests::scripted_model(vec![crate::tests::reply("Check types")])?;
        api.provider = Provider::Openai;
        let budget = BatchAdvice::default();
        assert!(automatic_brief("Rust", "E0308", Some((&budget, "로컬만"))).is_none());
        assert!(automatic_brief("no advisor", "E0308", Some((&budget, "Rust"))).is_none());
        let attempt = || async {
            if let Some(text) = automatic_brief(
                "Rust private-project",
                "E0308",
                Some((&budget, "private master goal")),
            ) {
                return ask(&api, &text, Some(&budget)).await.map(Some);
            }
            Ok(None)
        };
        let (a, b, c, d) = tokio::join!(attempt(), attempt(), attempt(), attempt());
        assert_eq!(
            [a?, b?, c?, d?].into_iter().flatten().collect::<Vec<_>>(),
            ["Check types"]
        );
        assert!(!budget.active());
        let calls = server.join().unwrap()?;
        assert_eq!(calls.len(), 1);
        let input = calls[0]["input"].to_string();
        assert!(input.contains("rust") && input.contains("E0308"));
        assert!(!input.contains("private") && !input.contains("master"));
        assert!(calls[0].get("tools").is_none());
        Ok(())
    }

    #[tokio::test]
    async fn advice_is_one_text_only_call() -> Result<()> {
        assert!(validate(&json!({"provider":""}))?.is_none());
        assert!(validate(&json!({"provider":"ollama","model":"x"})).is_err());
        for p in ["openai", "claude", "gemini", "grok"] {
            assert!(validate(&json!({"provider":p,"model":"example"}))?.is_some());
        }
        let (mut api, worker) =
            crate::tests::scripted_model(vec![crate::tests::reply("Check boundaries")])?;
        api.provider = Provider::Openai;
        assert_eq!(
            ask(&api, "Write a counter", None).await?,
            "Check boundaries"
        );
        let req = worker.join().unwrap()?;
        assert_eq!(req.len(), 1);
        assert_eq!(
            req[0]["input"],
            json!([{"role":"user","content":"Write a counter"}])
        );
        assert!(req[0].get("tools").is_none());
        assert_eq!(req[0]["max_output_tokens"], 1536);
        Ok(())
    }
}
