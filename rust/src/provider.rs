use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{env, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Provider {
    Openai,
    Claude,
    Grok,
    Gemini,
    Ollama,
    CodexCli,
    ClaudeCli,
    GrokCli,
}

use Provider::*;
const GLIMMER: &str = "muse-glimmer-1.5:30b";
static DISCOVERED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

pub(crate) fn configured_model(name: &str) -> Option<String> {
    crate::settings::get(name)
        .or_else(|| env::var(name).ok())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| global(name))
}

pub(crate) fn installed_model(tags: &Value, preferred: Option<&str>) -> Option<String> {
    let mut candidates = tags["models"].as_array()?.iter().filter_map(|entry| {
        let name = entry["name"].as_str()?;
        let lower = name.to_ascii_lowercase();
        (!name.is_empty()
            && name.len() <= 160
            && !lower.contains("cloud")
            && !lower.contains("embed")
            && entry["remote_host"].is_null()
            && entry["remote_model"].is_null()
            && entry["size"].as_u64()? > 1_000_000)
            .then_some(name)
    });
    if let Some(name) = preferred {
        return candidates
            .any(|m| m == name || m.strip_suffix(":latest") == Some(name))
            .then(|| name.to_owned());
    }
    candidates
        .min_by_key(|name| match *name {
            GLIMMER => 0,
            "inkling-2-mini:26b-a5b-nvfp4" => 1,
            "qwen3:1.7b" => 2,
            _ => 3,
        })
        .map(str::to_owned)
}

async fn discover_model() -> Option<String> {
    let tags: Value = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .ok()?
        .get("http://127.0.0.1:11434/api/tags")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    installed_model(&tags, configured_model("OLLAMA_MODEL").as_deref())
}

pub const ALL: [Provider; 8] = [
    Openai, Claude, Grok, Gemini, Ollama, CodexCli, ClaudeCli, GrokCli,
];

fn file() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("missing home")?
        .join(".supercode/.env"))
}
fn global(name: &str) -> Option<String> {
    if let Some(value) = crate::settings::get(name) {
        return Some(value);
    }
    dotenvy::from_path_iter(file().ok()?)
        .ok()?
        .flatten()
        .find(|(k, v)| k == name && !v.trim().is_empty())
        .map(|(_, v)| v)
}
impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Openai => "openai",
            Claude => "claude",
            Grok => "grok",
            Gemini => "gemini",
            Ollama => "ollama",
            CodexCli => "codex-cli",
            ClaudeCli => "claude-cli",
            GrokCli => "grok-cli",
        }
    }
    pub fn parse(s: &str) -> Result<Self> {
        ALL.into_iter()
            .find(|p| p.name() == s)
            .context("unknown provider")
    }
    pub async fn selected(local: bool, choice: Option<Self>) -> Result<Self> {
        let configured = if !local && choice.is_none() {
            global("SUPERCODE_PROVIDER")
                .map(|s| Self::parse(&s))
                .transpose()?
        } else {
            None
        };
        let choice = choice.or(configured);
        if choice.is_none_or(|p| p == Ollama) && DISCOVERED.get().is_none() {
            let _ = DISCOVERED.set(discover_model().await);
        }
        if local {
            ensure!(choice.is_none_or(|p| p == Ollama), "--local selects Ollama");
            return Ok(Ollama);
        }
        if let Some(p) = choice {
            return Ok(p);
        }
        Ok(if DISCOVERED.get().is_some_and(Option::is_some) {
            Ollama
        } else {
            Openai
        })
    }
    pub fn url(self) -> &'static str {
        match self {
            CodexCli | ClaudeCli | GrokCli => "",
            Openai => crate::API,
            Ollama => "http://127.0.0.1:11434/v1/responses",
            Claude => "https://api.anthropic.com/v1/chat/completions",
            Grok => "https://api.x.ai/v1/chat/completions",
            Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
        }
    }
    pub fn chat(self) -> bool {
        matches!(self, Claude | Grok | Gemini)
    }
    pub(crate) fn vars(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Openai => ("OPENAI_API_KEY", "OPENAI_MODEL", "gpt-5.4-mini"),
            Claude => ("ANTHROPIC_API_KEY", "ANTHROPIC_MODEL", "claude-sonnet-4-6"),
            Grok => ("XAI_API_KEY", "XAI_MODEL", "grok-4.7"),
            Gemini => ("GEMINI_API_KEY", "GEMINI_MODEL", "gemini-helium"),
            Ollama => ("", "OLLAMA_MODEL", GLIMMER),
            CodexCli => ("", "CODEX_CLI_MODEL", "default"),
            ClaudeCli => ("", "CLAUDE_CLI_MODEL", "default"),
            GrokCli => ("", "GROK_CLI_MODEL", "default"),
        }
    }
    fn key(self) -> Option<String> {
        let name = self.vars().0;
        if name.is_empty() {
            return None;
        }
        crate::api_key(
            name,
            crate::settings::get(name)
                .filter(|k| !k.trim().is_empty())
                .or_else(|| env::var(name).ok()),
            ".env".as_ref(),
            &file().ok()?,
        )
    }
    pub fn credentials(self) -> Result<Option<String>> {
        if self == Ollama || self.cli().is_some() {
            return Ok(None);
        }
        Ok(Some(self.key().with_context(|| {
            format!("Set {} in Setup, the environment or .env", self.vars().0)
        })?))
    }
    pub fn model(self) -> String {
        let (_, name, default) = self.vars();
        configured_model(name)
            .or_else(|| {
                if self == Ollama {
                    DISCOVERED.get().cloned().flatten()
                } else {
                    None
                }
            })
            .unwrap_or(default.into())
    }
    pub fn settings(self) -> Value {
        let providers=ALL.map(|p|{
            let (key,_,_)=p.vars();
            let saved=!key.is_empty() && crate::settings::get(key).is_some_and(|k|!k.trim().is_empty());
            if let Some(cli)=p.cli(){
                return json!({"name":p.name(),"model":p.model(),"keyName":"","saved":false,"configured":false,"cli":cli,"installed":p.executable().is_ok()});
            }
            json!({"name":p.name(),"model":p.model(),"keyName":key,"saved":saved,"configured":p==Ollama||p.key().is_some()})
        });
        json!({"active":self.name(),"providers":providers,"advisor":crate::advisor::config(),"askExternal":crate::access::ask(),"askBash":crate::settings::read().map(|v|v["WEB_ASK_BASH"]==true).unwrap_or(true)})
    }
    fn validate_key(self, key: &str) -> Result<()> {
        ensure!(
            !self.vars().0.is_empty()
                && !key.is_empty()
                && key.len() <= 1024
                && key.bytes().all(|c| c.is_ascii_graphic()),
            "invalid API key"
        );
        Ok(())
    }
    pub fn replace_key(self, key: &str) -> Result<()> {
        self.validate_key(key)?;
        crate::settings::update(json!({(self.vars().0):key}))
    }
    pub fn save(self, v: &Value) -> Result<()> {
        let (key_name, model_name, _) = self.vars();
        let model = v["model"].as_str().context("missing model")?;
        let key = v["key"].as_str().unwrap_or("");
        let valid = |s: &str| {
            s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._:/+".contains(&c))
        };
        ensure!(
            !model.is_empty()
                && model.len() <= 160
                && valid(model)
                && (self.cli().is_none() || !model.starts_with('-')),
            "invalid model ID"
        );
        if !key.is_empty() {
            self.validate_key(key)?;
        }
        ensure!(
            self == Ollama || self.cli().is_some() || !key.is_empty() || self.key().is_some(),
            "enter an API key"
        );
        let mut fields = json!({"SUPERCODE_PROVIDER":self.name()});
        if self == Ollama {
            crate::advisor::save(v, &mut fields)?;
        }
        if let Some(ask) = v.get("askExternal") {
            fields["ASK_EXTERNAL_FOLDER"] = json!(
                ask.as_bool()
                    .context("Invalid folder approval preference")?
            );
        }
        if let Some(ask) = v.get("askBash") {
            fields["WEB_ASK_BASH"] = json!(ask.as_bool().context("Invalid approval preference")?);
        }
        fields[model_name] = json!(model);
        if !key.is_empty() {
            fields[key_name] = json!(key)
        }
        crate::settings::update(fields)
    }
}

// Translate the persisted Responses transcript at the provider boundary.
pub fn request(body: &Value) -> Result<Value> {
    let mut messages = vec![json!({"role":"system","content":body["instructions"]})];
    for item in body["input"].as_array().context("invalid input")? {
        let content = &item["content"];
        if item["role"] == "user" {
            let text = if let Some(parts) = content.as_array() {
                Value::Array(
                    parts
                        .iter()
                        .map(|p| {
                            if p["type"] == "input_image" {
                                json!({"type":"image_url","image_url":{"url":p["image_url"]}})
                            } else {
                                json!({"type":"text","text":p["text"]})
                            }
                        })
                        .collect(),
                )
            } else {
                content.clone()
            };
            messages.push(json!({"role":"user","content":text}));
        } else {
            match item["type"].as_str() {
                Some("message") => {
                    let text = content
                        .as_array()
                        .context("invalid message")?
                        .iter()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    messages.push(json!({"role":"assistant","content":text}));
                }
                Some("function_call") => {
                    if item["call_id"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("call_shell_"))
                    {
                        continue;
                    }
                    let mut call = json!({"id":item["call_id"],"type":"function","function":{"name":item["name"],"arguments":item["arguments"]}});
                    if let Some(extra) = item.get("extra_content") {
                        call["extra_content"] = extra.clone()
                    }
                    messages.push(json!({"role":"assistant","tool_calls":[call]}));
                }
                Some("function_call_output") => {
                    if item["call_id"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("call_shell_"))
                    {
                        messages.push(json!({"role":"assistant","content":item["output"]}));
                    } else {
                        messages.push(json!({"role":"tool","tool_call_id":item["call_id"],"content":item["output"]}))
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = json!({"model":body["model"],"messages":messages,"max_tokens":8192});
    if let Some(tools) = body["tools"].as_array() {
        out["tools"] = Value::Array(tools.iter().map(|tool|json!({"type":"function","function":{"name":tool["name"],"description":tool["description"],"parameters":tool["parameters"]}})).collect());
    }
    Ok(out)
}
pub fn response(data: &Value) -> Result<Value> {
    let choice = &data["choices"][0];
    ensure!(
        matches!(
            choice["finish_reason"].as_str(),
            Some("stop" | "tool_calls")
        ),
        "incomplete model response ({})",
        choice["finish_reason"]
    );
    let msg = &choice["message"];
    let mut rows = vec![];
    if let Some(text) = msg["content"].as_str().filter(|t| !t.is_empty()) {
        rows.push(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}))
    }
    if let Some(calls) = msg["tool_calls"].as_array() {
        for call in calls {
            let f = &call["function"];
            let mut row = json!({"type":"function_call","call_id":call["id"],"name":f["name"],"arguments":f["arguments"]});
            if let Some(extra) = call.get("extra_content") {
                row["extra_content"] = extra.clone()
            }
            rows.push(row)
        }
    }
    Ok(json!({"status":"completed","output":rows}))
}

impl Provider {
    pub async fn models(self, input: &str) -> Result<Value> {
        let url = match self {
            CodexCli | GrokCli => return self.cli_models().await,
            ClaudeCli => return Ok(json!({"models":["default"]})),
            Openai => "https://api.openai.com/v1/models",
            Claude => "https://api.anthropic.com/v1/models",
            Gemini => "https://generativelanguage.googleapis.com/v1beta/models",
            Grok => "https://api.x.ai/v1/models",
            Ollama => "http://127.0.0.1:11434/api/tags",
        };
        if !input.is_empty() {
            self.validate_key(input)?;
        }
        let key = if self == Ollama {
            String::new()
        } else if input.trim().is_empty() {
            self.credentials()?.unwrap_or_default()
        } else {
            input.trim().to_string()
        };
        let mut builder = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none());
        if self == Ollama {
            builder = builder.no_proxy()
        }
        let client = builder.build()?;
        let mut models = std::collections::BTreeSet::new();
        let mut cursor = String::new();
        for _ in 0..20 {
            let mut endpoint = reqwest::Url::parse(url)?;
            if self == Claude {
                endpoint.query_pairs_mut().append_pair("limit", "100");
            }
            if self == Gemini {
                endpoint.query_pairs_mut().append_pair("pageSize", "1000");
            }
            if !cursor.is_empty() {
                endpoint.query_pairs_mut().append_pair(
                    if self == Claude {
                        "after_id"
                    } else {
                        "pageToken"
                    },
                    &cursor,
                );
            }
            let req = client.get(endpoint);
            let req = match self {
                Ollama => req,
                Claude => req
                    .header("x-api-key", &key)
                    .header("anthropic-version", "2023-06-01"),
                Gemini => req.header("x-goog-api-key", &key),
                _ => req.bearer_auth(&key),
            };
            let response = req.send().await.context("Cannot reach model provider")?;
            ensure!(
                response.status().is_success(),
                "Model list request failed ({})",
                response.status()
            );
            let page: Value = response.json().await.context("Invalid model list")?;
            for item in page["data"]
                .as_array()
                .or_else(|| page["models"].as_array())
                .context("Missing model list")?
            {
                if self == Gemini
                    && item["supportedGenerationMethods"]
                        .as_array()
                        .is_some_and(|a| !a.iter().any(|m| m == "generateContent"))
                {
                    continue;
                }
                if let Some(name) = item["id"].as_str().or_else(|| item["name"].as_str()) {
                    models.insert(name.trim_start_matches("models/").to_string());
                }
            }
            let next = match self {
                Claude if page["has_more"] == true => page["last_id"].as_str(),
                Gemini => page["nextPageToken"].as_str(),
                _ => None,
            };
            let Some(next) = next.filter(|s| !s.is_empty() && *s != cursor) else {
                break;
            };
            cursor = next.to_owned();
        }
        Ok(json!({"models":models}))
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    #[test]
    fn local_preference_is_installed_only_and_respects_explicit_model() {
        let tags = json!({"models":[
            {"name":"cloud:latest","size":5000000},
            {"name":"remote","size":5000000,"remote_host":"example.invalid"},
            {"name":"tiny","size":32},
            {"name":"qwen3:1.7b","size":5000000},
            {"name":"custom:latest","size":5000000},
            {"name":GLIMMER,"size":5000000}
        ]});
        assert_eq!(installed_model(&tags, None).as_deref(), Some(GLIMMER));
        assert_eq!(
            installed_model(&tags, Some("custom")).as_deref(),
            Some("custom")
        );
        for name in ["tiny", "cloud:latest", "remote", "missing"] {
            assert!(installed_model(&tags, Some(name)).is_none());
        }
        assert!(installed_model(&json!({"models":[]}), None).is_none());
    }
}
