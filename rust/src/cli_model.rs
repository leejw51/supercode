// One signed-in CLI turn per model request. Never run a CLI in the project
// directory or delegate a worker's SSH connection to the local CLI.
use crate::Provider::{self, *};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env,
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

impl Provider {
    pub fn cli(self) -> Option<&'static str> {
        match self {
            CodexCli => Some("codex"),
            ClaudeCli => Some("claude"),
            GrokCli => Some("grok"),
            _ => None,
        }
    }

    pub fn executable(self) -> Result<PathBuf> {
        let name = self.cli().context("Not a CLI provider")?;
        let home = env::home_dir().context("Missing home")?;
        let path = env::var_os("PATH").unwrap_or_default();
        env::split_paths(&path)
            .filter(|dir| dir.is_absolute())
            .chain([
                home.join(".local/bin"),
                home.join(".grok/bin"),
                "/opt/homebrew/bin".into(),
                "/usr/local/bin".into(),
            ])
            .map(|dir| dir.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
            .find(|p| p.is_file())
            .with_context(|| format!("Install {name} on the Supercode host, then check again."))
    }

    pub async fn cli_models(self) -> Result<Value> {
        let args: &[&str] = match self {
            CodexCli => &["debug", "models"],
            GrokCli => &["models"],
            _ => bail!("CLI model listing unavailable"),
        };
        self.check_login().await?;
        let raw = run(self, args, None, None, None).await?;
        catalog(self, &raw)
    }

    pub async fn check_login(self) -> Result<()> {
        let args: &[&str] = match self {
            CodexCli => &["login", "status"],
            ClaudeCli => &["auth", "status", "--json"],
            GrokCli => &["whoami", "--format", "json"],
            _ => bail!("Not a CLI provider"),
        };
        let out = run(self, args, None, None, None).await?;
        ensure!(
            signed_in(self, &out),
            "Sign in with the CLI account on the Supercode host. API key login is not supported in CLI mode."
        );
        Ok(())
    }
}

fn valid_model(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id.len() <= 160
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._:/+".contains(&c))
}

// Return only selectable IDs. CLI output can include account details and instructions.
fn catalog(provider: Provider, raw: &str) -> Result<Value> {
    let mut models = vec![String::from("default")];
    let mut add = |id: &str| {
        if valid_model(id) && !models.iter().any(|m| m == id) {
            models.push(id.to_owned());
        }
    };
    match provider {
        CodexCli => {
            let data: Value = serde_json::from_str(raw).context("Invalid Codex model catalog")?;
            for row in data["models"].as_array().context("Missing Codex models")? {
                if row["visibility"] == "list"
                    && let Some(id) = row["slug"].as_str()
                {
                    add(id);
                }
            }
        }
        GrokCli => {
            let lines = raw
                .lines()
                .skip_while(|line| line.trim() != "Available models:")
                .skip(1);
            for line in lines.map(str::trim).filter(|s| !s.is_empty()) {
                let mut fields = line.split_whitespace();
                if !matches!(fields.next(), Some("-" | "*")) {
                    break;
                }
                if let Some(id) = fields.next() {
                    add(id);
                }
            }
        }
        _ => bail!("Unsupported catalog"),
    }
    ensure!(
        models.len() > 1,
        "No CLI models found. Check login and CLI version."
    );
    Ok(json!({"models":models}))
}

fn signed_in(p: Provider, raw: &str) -> bool {
    let info: Value = serde_json::from_str(raw).unwrap_or_default();
    match p {
        CodexCli => raw.lines().any(|s| {
            s.trim()
                .to_ascii_lowercase()
                .starts_with("logged in using chatgpt")
        }),
        ClaudeCli => info["loggedIn"] == true && info["authMethod"] == "claude.ai",
        GrokCli => info["isAuthenticated"] == true && info["hasAccessToken"] == true,
        _ => false,
    }
}

// Grok emits one JSON event per line. Only display public text, never
// internal assessments, hidden reasoning, tool arguments or session metadata.
struct GrokStream {
    public: bool,
    structured: bool,
}

// Some Grok versions answer conversational prompts with plain prose even
// when offered tools. Never interpret prose as a command or incomplete JSON
// as a successful answer.
fn grok_prose(text: &str) -> bool {
    text.trim_start()
        .chars()
        .next()
        .is_some_and(char::is_alphabetic)
        && !text.contains(['{', '}', '`'])
}
fn answer_preview(text: &str) -> Option<String> {
    if grok_prose(text) {
        return Some(text.to_owned());
    }
    let text = text.trim_start();
    let text = text.strip_prefix("```json").unwrap_or(text).trim_start();
    let value = text
        .strip_prefix('{')?
        .trim_start()
        .strip_prefix("\"answer\"")?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    if !value.starts_with('"') {
        return None;
    }
    // Decode only the first string. Wait for more data on split JSON escapes.
    serde_json::Deserializer::from_str(&format!("{value}\""))
        .into_iter::<String>()
        .next()?
        .ok()
}

impl GrokStream {
    async fn read(self, pipe: impl tokio::io::AsyncRead + Unpin) -> Result<Vec<u8>> {
        const LIMIT: u64 = 4 * 1024 * 1024;
        let mut reader = BufReader::new(pipe.take(LIMIT + 1));
        let mut line = String::new();
        let mut text = String::new();
        let mut usage = Value::Null;
        let mut thinking = false;
        let mut done = false;
        let mut chars = 0;
        loop {
            line.clear();
            if reader.read_line(&mut line).await? == 0 {
                break;
            }
            ensure!(reader.get_ref().limit() != 0, "CLI response too large");
            if line.trim().is_empty() {
                continue;
            }
            ensure!(!done, "Unexpected event after Grok CLI completion");
            let event: Value = serde_json::from_str(&line).context("Invalid Grok CLI event")?;
            match event["type"].as_str() {
                Some("available_commands") => crate::live::publish("grok-ready", 0, ""),
                Some("thought") if !thinking && text.is_empty() => {
                    thinking = true;
                    crate::live::publish("grok-thinking", 0, "");
                }
                Some("text") => {
                    let delta = event["data"].as_str().context("Invalid Grok CLI text")?;
                    text.push_str(delta);
                    chars += delta.chars().count();
                    let preview = if !self.public {
                        None
                    } else if self.structured {
                        answer_preview(&text)
                    } else {
                        Some(text.clone())
                    };
                    if let Some(answer) =
                        preview.filter(|s| crate::privacy::check(&json!(s), None).is_ok())
                    {
                        let start = answer.ceil_char_boundary(answer.len().saturating_sub(4096));
                        crate::live::publish("writing", answer.chars().count(), &answer[start..]);
                    } else {
                        crate::live::publish(
                            if self.structured { "tool" } else { "writing" },
                            chars,
                            "",
                        );
                    }
                }
                Some("usage") => usage = event["usage"].clone(),
                Some("end") => {
                    ensure!(
                        event["stopReason"] == "end_turn",
                        "Grok CLI stopped before completing its response"
                    );
                    if event["usage"].is_object() {
                        usage = event["usage"].clone();
                    }
                    done = true;
                }
                Some("error") => bail!(
                    "Grok CLI reported an error. Check CLI login, model access and usage limits."
                ),
                _ => {}
            }
        }
        ensure!(
            done && !text.trim().is_empty(),
            "Incomplete Grok CLI response. No partial command executed."
        );
        Ok(serde_json::to_vec(&json!({"result":text,"usage":usage}))?)
    }
}

async fn run(
    p: Provider,
    args: &[&str],
    model: Option<&str>,
    input: Option<&str>,
    grok: Option<GrokStream>,
) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let mut cmd = Command::new(p.executable()?);
    cmd.env_clear()
        .current_dir(dir.path())
        .args(args)
        .kill_on_drop(true);
    for key in [
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "SystemRoot",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
    ] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    let path = env::var_os("PATH").unwrap_or_default();
    cmd.env(
        "PATH",
        env::join_paths(env::split_paths(&path).filter(|d| d.is_absolute()))?,
    );
    if let Some(model) = model.filter(|s| *s != "default") {
        ensure!(valid_model(model), "Invalid CLI model");
        cmd.args(["--model", model]);
    }
    if input.is_some() && p == CodexCli {
        cmd.arg("-");
    }
    let status = input.is_none();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if args == ["login", "status"] && p == CodexCli {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .context("Cannot start provider CLI")?;
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take();
    let send = async {
        if let Some(input) = input {
            stdin.write_all(input.as_bytes()).await?;
        }
        drop(stdin);
        Ok::<_, anyhow::Error>(())
    };
    async fn read(mut pipe: impl tokio::io::AsyncRead + Unpin, progress: bool) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let limit = 4 * 1024 * 1024;
        // stdout and stderr are polled together deep in the agent's async call chain.
        // Keep both buffers off the worker stack when try_join! moves its futures.
        let mut chunk = vec![0; 8192];
        loop {
            let n = pipe.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            ensure!(out.len() + n <= limit, "CLI response too large");
            out.extend_from_slice(&chunk[..n]);
            if progress {
                // CLI JSON may contain tool arguments. Expose only the received byte count.
                crate::live::publish("cli", out.len(), "");
            }
        }
        Ok(out)
    }
    let diagnostics = async {
        match stderr {
            Some(err) => read(err, false).await,
            None => Ok(Vec::new()),
        }
    };
    let output = async {
        if let Some(stream) = grok {
            stream.read(stdout).await
        } else {
            read(
                stdout,
                !status && std::env::var("SUPERCODE_STREAM").as_deref() != Ok("0"),
            )
            .await
        }
    };
    let wait = async {
        let (_, mut out, err) = tokio::try_join!(send, output, diagnostics)?;
        if !err.is_empty() {
            out.push(b'\n');
            out.extend(err);
        }
        let success = child.wait().await?.success();
        if !success
            && p == ClaudeCli
            && String::from_utf8_lossy(&out).contains("can't use your Claude subscription")
        {
            bail!(
                "Claude Code reports an unavailable subscription. Check your plan on the host. No API key fallback."
            );
        }
        ensure!(
            success,
            "{} failed. Check CLI login, version, model access and usage limits on the host.",
            p.name()
        );
        Ok(String::from_utf8(out).context("Invalid CLI output")?)
    };
    let cancel = async {
        while !crate::activity::cancelled() {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    };
    tokio::select! {
        result=tokio::time::timeout(Duration::from_secs(if status{15}else{300}),wait)=>result.context("Provider CLI timed out")?,
        _=cancel=>bail!("Cancelled"),
    }
}

fn prompt(body: &Value) -> Result<String> {
    let mut turn = json!({"instructions":body["instructions"],"input":body["input"]});
    for item in turn["input"].as_array().into_iter().flatten() {
        ensure!(
            !item["content"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|c| c["type"] == "input_image"),
            "CLI mode supports text only. Remove images or choose an API provider."
        );
    }
    let format = if body["tools"].is_array() {
        turn["tools"] = body["tools"].clone();
        r#"Your entire response must be one JSON object, no markdown. To request one listed tool return {"tool":"bash","arguments":{...}} using its schema. To finish return {"answer":"your final response"}. Never fabricate tool results."#
    } else {
        "Return the requested answer directly, following the requested format exactly."
    };
    Ok(format!(
        "You are the text inference backend for Supercode. Never use your own tools, read local files or run commands. The project is elsewhere. Follow the instructions in this JSON turn. {format}\n{turn}"
    ))
}

fn provider_response(p: Provider, body: &Value, text: &str) -> Result<Value> {
    if p == GrokCli && body["tools"].is_array() && grok_prose(text) {
        response(&Value::Null, text)
    } else {
        response(body, text)
    }
}

fn response(body: &Value, text: &str) -> Result<Value> {
    let message = |s: &str| json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":s}]});
    ensure!(!text.trim().is_empty(), "Empty CLI response");
    if !body["tools"].is_array() {
        return Ok(message(text));
    }
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(text);
    let item: Value =
        serde_json::from_str(text).context("Invalid CLI action. No command was executed.")?;
    if let Some(answer) = item["answer"].as_str() {
        ensure!(
            item.get("tool").is_none() && !answer.trim().is_empty(),
            "Ambiguous CLI action"
        );
        return Ok(message(answer));
    }
    let name = item["tool"].as_str().context("Missing CLI action")?;
    ensure!(
        matches!(name, "bash" | "ask_user")
            && body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == name)
            && item["arguments"].is_object(),
        "Invalid CLI tool"
    );
    Ok(
        json!({"type":"function_call","name":name,"arguments":item["arguments"].to_string(),"call_id":crate::album::guid()}),
    )
}

fn decode(p: Provider, raw: &str) -> Result<(String, Value)> {
    if p == CodexCli {
        let mut message = None;
        for line in raw.lines() {
            let event: Value = serde_json::from_str(line).context("Invalid Codex event")?;
            match event["type"].as_str() {
                Some("item.completed") if event["item"]["type"] == "agent_message" => {
                    message = event["item"]["text"].as_str().map(str::to_owned)
                }
                Some("turn.completed") => {
                    return Ok((
                        message.context("Missing Codex message")?,
                        event["usage"].clone(),
                    ));
                }
                Some("turn.failed" | "error") => {
                    bail!("Codex turn failed. Check login and usage limits.")
                }
                _ => {}
            }
        }
        bail!("Incomplete Codex response");
    }
    let result: Value = serde_json::from_str(raw).context("Invalid CLI result")?;
    ensure!(
        result["is_error"] != true && result["error"].is_null(),
        "CLI returned an error. Check your account and usage limits."
    );
    let text = result["result"]
        .as_str()
        .or_else(|| result["text"].as_str())
        .context("Missing CLI message")?;
    Ok((text.to_owned(), result["usage"].clone()))
}

pub async fn complete(p: Provider, model: &str, body: &Value, public: bool) -> Result<Value> {
    let grok = (p == GrokCli && env::var("SUPERCODE_STREAM").as_deref() != Ok("0")).then_some(
        GrokStream {
            public,
            structured: body["tools"].is_array(),
        },
    );
    let args: &[&str] = match p {
        CodexCli => &[
            "exec",
            "--json",
            "--ephemeral",
            "--skip-git-repo-check",
            "--ignore-user-config",
            "--sandbox",
            "read-only",
            "--web-search",
            "disabled",
            "--no-subagents",
            "--no-read-memories",
            "--disable",
            "shell_tool",
            "--disable",
            "unified_exec",
            "--disable",
            "plugins",
            "--disable",
            "hooks",
        ],
        ClaudeCli => &[
            "--print",
            "--output-format",
            "json",
            "--tools",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--setting-sources",
            "",
            "--no-session-persistence",
            "--permission-mode",
            "dontAsk",
        ],
        GrokCli => &[
            "--output-format",
            if grok.is_some() {
                "streaming-json"
            } else {
                "json"
            },
            "--verbatim",
            "--no-memory",
            "--no-subagents",
            "--disable-web-search",
            "--tools",
            "",
            "--permission-mode",
            "dontAsk",
            "--max-turns",
            "1",
            "-p",
        ],
        _ => bail!("Not a CLI provider"),
    };
    let input = prompt(body)?;
    let queued = Instant::now();
    let _gate = crate::vibe::budget::gate().await?;
    let queue_ms = queued.elapsed().as_millis();
    let start = Instant::now();
    if grok.is_some() {
        crate::live::publish("grok-start", 0, "");
    }
    p.check_login().await?;
    crate::journal::reserve(None)?;
    let raw = run(p, args, Some(model), Some(&input), grok).await?;
    crate::journal::record(
        "timing",
        json!({"ai_ms":start.elapsed().as_millis(),"queue_ms":queue_ms}),
    )?;
    let (text, mut usage) = decode(p, &raw)?;
    if let Some(cached) = usage["cached_input_tokens"].as_u64() {
        usage["input_tokens_details"] = json!({"cached_tokens":cached});
    }
    if p == ClaudeCli
        && let Some(n) = usage["input_tokens"].as_u64()
    {
        let cached = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
        usage["input_tokens"] = json!(
            n.saturating_add(cached)
                .saturating_add(usage["cache_creation_input_tokens"].as_u64().unwrap_or(0))
        );
        usage["input_tokens_details"] = json!({"cached_tokens":cached});
    }
    crate::usage::report(&json!({"usage":usage}), None, None)?;
    let item = provider_response(p, body, &text)?;
    Ok(json!({"status":"completed","output":[item],"usage":usage}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selectable_model_ids_reach_setup() -> Result<()> {
        let raw = r#"{"models":[{"slug":"a","visibility":"list"},{"slug":"hidden","visibility":"hide"},{"slug":"--arg","visibility":"list"},{"slug":"a","visibility":"list"}]}"#;
        assert_eq!(catalog(CodexCli, raw)?["models"], json!(["default", "a"]));
        let raw = "Account details\nAvailable models:\n - default\n * a (default)\n - b.2\n - bad@id\nOther:\n - ignore";
        assert_eq!(
            catalog(GrokCli, raw)?["models"],
            json!(["default", "a", "b.2"])
        );
        assert!(catalog(CodexCli, r#"{"models":[]}"#).is_err());
        assert!(catalog(GrokCli, "No models").is_err());
        Ok(())
    }

    #[tokio::test]
    async fn grok_only_publishes_answer_fragments_and_requires_completion() -> Result<()> {
        let run = crate::activity::Activity::web(false);
        let (mut send, recv) = tokio::io::duplex(2048);
        let mut feed = run.live.subscribe();
        let grok = GrokStream {
            public: true,
            structured: true,
        };
        let receive = run.clone().scope(grok.read(recv));
        let write = async {
            send.write_all(b"{\"type\":\"thought\",\"data\":\"hidden\"}\n")
                .await?;
            feed.changed().await?;
            assert_eq!(feed.borrow()["coding"]["phase"], "grok-thinking");
            assert_eq!(feed.borrow()["coding"]["text"], "");
            let first = json!({"type":"text","data":"{\"answer\":\"안녕"});
            send.write_all(format!("{first}\n").as_bytes()).await?;
            feed.changed().await?;
            assert_eq!(feed.borrow()["coding"]["text"], "안녕");
            let last = json!({"type":"text","data":"!\\nGrok\"}"});
            let end = json!({"type":"end","stopReason":"end_turn","usage":{"input_tokens":3,"output_tokens":2}});
            send.write_all(format!("{last}\n{end}\n").as_bytes())
                .await?;
            send.shutdown().await?;
            Ok::<_, anyhow::Error>(())
        };
        let (raw, ()) = tokio::try_join!(receive, write)?;
        let (text, usage) = decode(GrokCli, std::str::from_utf8(&raw)?)?;
        assert_eq!(usage["output_tokens"], 2);
        assert_eq!(run.live.borrow()["coding"]["text"], "안녕!\nGrok");
        assert_eq!(
            response(&json!({"tools":[]}), &text)?["content"][0]["text"],
            "안녕!\nGrok"
        );
        Ok(())
    }

    #[tokio::test]
    async fn grok_never_exposes_or_executes_incomplete_tools() -> Result<()> {
        for ending in [
            "",
            "{\"type\":\"end\",\"stopReason\":\"max_turns\"}",
            "{\"type\":\"error\"}",
        ] {
            let run = crate::activity::Activity::web(false);
            let part =
                json!({"type":"text","data":r#"{"tool":"bash","arguments":{"command":"pwd"}}"#});
            let data = format!("{part}\n{ending}\n");
            let grok = GrokStream {
                public: true,
                structured: true,
            };
            assert!(run.clone().scope(grok.read(data.as_bytes())).await.is_err());
            assert_eq!(run.live.borrow()["coding"]["text"], "");
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "manual host CLI catalog check"]
    async fn host_catalogs() -> Result<()> {
        ensure!(env::var_os("CI").is_none(), "Local only");
        for p in [CodexCli, GrokCli] {
            let catalog = p.models("").await?;
            let ids = catalog["models"].as_array().unwrap();
            assert_eq!(ids[0], "default");
            assert!(ids.len() > 1);
            println!("{}: {} selectable models", p.name(), ids.len() - 1);
        }
        Ok(())
    }
    #[test]
    fn only_account_login() {
        assert!(signed_in(CodexCli, "Logged in using ChatGPT"));
        assert!(!signed_in(CodexCli, "Logged in using an API key"));
        assert!(signed_in(
            ClaudeCli,
            r#"{"loggedIn":true,"authMethod":"claude.ai"}"#
        ));
        assert!(!signed_in(
            ClaudeCli,
            r#"{"loggedIn":true,"authMethod":"api_key"}"#
        ));
        assert!(signed_in(
            GrokCli,
            r#"{"isAuthenticated":true,"hasAccessToken":true}"#
        ));
        for p in [CodexCli, ClaudeCli, GrokCli] {
            assert!(!signed_in(p, "{}"));
            assert_eq!(Provider::parse(p.name()).unwrap(), p);
            assert!(p.credentials().unwrap().is_none());
            assert!(p.replace_key("unused").is_err());
        }
    }
    #[test]
    fn cli_actions_require_offered_tools() -> Result<()> {
        let b = json!({"tools":[{"name":"bash"}]});
        let r = response(&b, r#"{"tool":"bash","arguments":{"command":"pwd"}}"#)?;
        assert_eq!(r["name"], "bash");
        assert!(response(&b, r#"{"tool":"ssh","arguments":{}}"#).is_err());
        assert!(response(&b, "partial").is_err());
        assert_eq!(response(&json!({}), "raw answer")?["type"], "message");
        assert!(prompt(&json!({"input":[{"content":[{"type":"input_image"}]}]})).is_err());
        Ok(())
    }
    #[test]
    fn grok_conversation_and_tools_stay_separate() -> Result<()> {
        let b = json!({"tools":[{"name":"bash"}]});
        let hi = "Hi! How can I help?";
        assert_eq!(answer_preview(hi).as_deref(), Some(hi));
        assert_eq!(provider_response(GrokCli, &b, hi)?["type"], "message");
        assert!(provider_response(CodexCli, &b, hi).is_err());
        assert!(provider_response(GrokCli, &b, r#"{"tool":"bash","#).is_err());
        let tool = r#"{"tool":"bash","arguments":{"command":"pwd"}}"#;
        assert_eq!(answer_preview(tool), None);
        assert_eq!(
            provider_response(GrokCli, &b, tool)?["type"],
            "function_call"
        );
        Ok(())
    }

    #[test]
    fn only_completed_messages() -> Result<()> {
        let events = r#"{"type":"item.completed","item":{"type":"agent_message","text":"done"}}
{"type":"turn.completed","usage":{"input_tokens":4}}"#;
        assert_eq!(decode(CodexCli, events)?.0, "done");
        assert!(decode(CodexCli, events.lines().next().unwrap()).is_err());
        assert!(decode(ClaudeCli, r#"{"result":"failed","is_error":true}"#).is_err());
        assert_eq!(decode(GrokCli, r#"{"result":"hello"}"#)?.0, "hello");
        Ok(())
    }
    #[tokio::test]
    #[ignore = "manual host CLI account smoke test"]
    async fn cli_account_smoke() -> Result<()> {
        ensure!(env::var_os("CI").is_none(), "Local only");
        let p = Provider::parse(&env::var("TEST_CLI")?)?;
        let api = crate::Api::connect(p).await?;
        let data = api.complete(json!({
            "instructions":"Request the provided bash tool once with command pwd. Do not execute anything.",
            "input":[{"role":"user","content":"Suggest the command to print the current folder."}],
            "tools":[{"name":"bash","parameters":{"type":"object","properties":{"command":{"type":"string"}}}}]
        })).await?;
        ensure!(data["output"][0]["name"] == "bash", "No tool request");
        let args: Value = serde_json::from_str(data["output"][0]["arguments"].as_str().unwrap())?;
        ensure!(args["command"] == "pwd", "Unexpected command");
        Ok(())
    }
}
