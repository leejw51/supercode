// Cloud advice is explicitly requested per prompt. Never forward the local transcript.
use crate::{Api, Provider, activity, journal, settings, task};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub fn config() -> Value {
    json!({"provider":settings::get("ADVISOR_PROVIDER").unwrap_or_default(),"model":settings::get("ADVISOR_MODEL").unwrap_or_default()})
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
        ensure!(
            provider.credentials()?.is_some(),
            "Save a key for this provider first"
        );
        (provider.name(), model)
    } else {
        ("", String::new())
    };
    fields["ADVISOR_PROVIDER"] = json!(name);
    fields["ADVISOR_MODEL"] = json!(model);
    Ok(())
}

pub async fn consult(prompt: &str) -> Result<String> {
    let (p, model) = validate(&config())?.context("Choose an advisor in Setup → Ollama first")?;
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 8192,
        "Advisor accepts 1–8192 bytes of task text"
    );
    let api = Api {
        provider: p,
        key: p.credentials()?,
        url: p.url().to_owned(),
        h3: false,
        model,
        client: reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(std::time::Duration::from_secs(90))
            .build()?,
    };
    ask(&api, prompt).await
}

async fn ask(api: &Api, prompt: &str) -> Result<String> {
    activity::show(format!(
        "💡 Consulting {} · one paid request",
        api.provider.name()
    ));
    journal::record(
        "advisor_requested",
        json!({"provider":api.provider.name(),"model":api.model}),
    )?;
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
        assert_eq!(ask(&api, "Write a counter").await?, "Check boundaries");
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
