// Public text and filtered source previews are display only. Raw tool arguments
// and reasoning stay private. Only a terminal response can enter the loop.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::time::Duration;

// Provider messages may echo the prompt or credentials. Only expose known codes.
#[derive(Debug)]
pub struct Failure(pub &'static str);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 == "credit_balance_exhausted" {
            return write!(
                f,
                "API credits exhausted (credit_balance_exhausted). Add API credits or select a local model in Setup."
            );
        }
        if self.0 == "insufficient_quota" {
            return write!(
                f,
                "API credits or quota exhausted ({}). Check API billing or select another model in Setup.",
                self.0
            );
        }
        write!(
            f,
            "Provider stream error ({}). No partial command executed.",
            self.0
        )
    }
}
impl std::error::Error for Failure {}

impl Failure {
    fn from_event(event: &Value) -> Self {
        let error = if event["error"].is_null() {
            event
        } else {
            &event["error"]
        };
        let code = error["code"]
            .as_str()
            .or_else(|| error["type"].as_str())
            .unwrap_or_default();
        Self(match code {
            "context_length_exceeded" | "request_too_large" | "context_window_exceeded" => {
                "context_length_exceeded"
            }
            "rate_limit_exceeded" | "rate_limit_error" => "rate_limit_exceeded",
            "credit_balance_exhausted" => "credit_balance_exhausted",
            "insufficient_quota" => "insufficient_quota",
            _ if error["type"] == "insufficient_quota" => "insufficient_quota",
            "invalid_api_key" | "authentication_error" => "authentication_error",
            "invalid_request_error" | "invalid_value" | "invalid_prompt" => "invalid_request",
            "model_not_found" => "model_not_found",
            "content_filter" | "content_policy_violation" => "content_filter",
            "unsupported_parameter" => "unsupported_parameter",
            "server_error"
            | "internal_server_error"
            | "overloaded_error"
            | "service_unavailable" => "server_error",
            "timeout" | "request_timeout" => "timeout",
            _ => "unclassified",
        })
    }

    pub fn transient(&self) -> bool {
        matches!(
            self.0,
            "server_error" | "rate_limit_exceeded" | "timeout" | "disconnected"
        )
    }
}

#[derive(Default)]
struct Events {
    pending: Vec<u8>,
    text: String,
    draft: Option<(u64, crate::code_preview::Draft)>,
    chat: Value,
    native: String,
    structured: bool,
    public: bool,
    chars: usize,
    size: usize,
}
impl Events {
    fn progress(&mut self, phase: &str, delta: &str) {
        self.chars += delta.chars().count();
        let mut display = "";
        if phase == "writing" && self.public {
            self.text.push_str(delta);
            if self.text.len() > 4096 {
                self.text
                    .drain(..self.text.ceil_char_boundary(self.text.len() - 4096));
            }
            if crate::privacy::check(&Value::String(self.text.clone()), None).is_ok() {
                display = &self.text;
            }
        }
        crate::live::publish(phase, self.chars, display);
    }
    fn arguments(&mut self, index: u64, delta: &str) {
        if self.draft.as_ref().map(|d| d.0) != Some(index) {
            self.draft = Some((index, Default::default()));
        }
        if let Some((_, draft)) = &mut self.draft {
            draft.delta(delta);
        }
        self.progress("tool", delta);
        crate::activity::preview("Preparing Bash", "waiting for complete arguments");
    }
    fn chat_frame(&mut self, frame: &Value) -> Result<()> {
        if self.chat.is_null() {
            self.chat = json!({"choices":[{"message":{"content":"","tool_calls":[]}}]});
        }
        if !frame["usage"].is_null() {
            self.chat["usage"] = frame["usage"].clone();
        }
        let choice = &frame["choices"][0];
        let delta = &choice["delta"];
        if let Some(s) = delta["content"].as_str() {
            self.progress("writing", s);
            append(&mut self.chat["choices"][0]["message"]["content"], s)?;
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for call in calls {
                let i = call["index"].as_u64().context("Missing tool index")?;
                ensure!(i < 128, "Invalid tool index");
                let args = call["function"]["arguments"].as_str().unwrap_or_default();
                self.arguments(i, args);
                let rows = self.chat["choices"][0]["message"]["tool_calls"]
                    .as_array_mut()
                    .unwrap();
                ensure!(i as usize <= rows.len(), "Unexpected tool order");
                if i as usize == rows.len() {
                    rows.push(json!({"function":{"name":"","arguments":""}}));
                }
                let row = &mut rows[i as usize];
                for key in ["id", "type", "extra_content"] {
                    if !call[key].is_null() {
                        row[key] = call[key].clone();
                    }
                }
                append(
                    &mut row["function"]["name"],
                    call["function"]["name"].as_str().unwrap_or_default(),
                )?;
                append(&mut row["function"]["arguments"], args)?;
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.chat["choices"][0]["finish_reason"] = json!(reason);
        }
        Ok(())
    }
    fn accept(&mut self, chunk: &[u8]) -> Result<Option<Value>> {
        self.size += chunk.len();
        ensure!(self.size <= 64 * 1024 * 1024, "Oversized response stream");
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            ensure!(
                self.pending.len() + part.len() <= 16 * 1024 * 1024,
                "Oversized response event"
            );
            self.pending.extend_from_slice(part);
            if !part.ends_with(b"\n") {
                continue;
            }
            let line = std::mem::take(&mut self.pending);
            let line = std::str::from_utf8(&line)?.trim();
            let data = if let Some(data) = line.strip_prefix("data:") {
                data.trim()
            } else if line.starts_with('{') {
                line
            } else {
                continue;
            };
            if data.is_empty() {
                continue;
            }
            if data == "[DONE]" {
                ensure!(
                    self.chat["choices"][0]["finish_reason"].is_string(),
                    "Incomplete chat stream"
                );
                return Ok(Some(self.chat.take()));
            }
            let mut frame: Value = serde_json::from_str(data)?;
            if !frame["error"].is_null() || frame["type"] == "error" {
                return Err(Failure::from_event(&frame).into());
            }
            if frame["type"] == "response.failed" || frame["response"]["status"] == "failed" {
                return Err(Failure::from_event(&frame["response"]).into());
            }
            if frame["choices"].is_array() {
                self.chat_frame(&frame)?;
                continue;
            }
            if let Some(done) = frame["done"].as_bool() {
                let delta = frame["message"]["content"].as_str().unwrap_or_default();
                if self.structured {
                    self.arguments(0, delta);
                } else {
                    self.progress("writing", delta);
                }
                self.native.push_str(delta);
                if done {
                    frame["message"]["content"] = Value::String(std::mem::take(&mut self.native));
                    return Ok(Some(frame));
                }
                continue;
            }
            match frame["type"].as_str() {
                Some("response.output_text.delta") => {
                    self.progress("writing", frame["delta"].as_str().unwrap_or_default())
                }
                Some("response.function_call_arguments.delta") => {
                    if let (Some(index), Some(delta)) =
                        (frame["output_index"].as_u64(), frame["delta"].as_str())
                    {
                        self.arguments(index, delta);
                    }
                }
                Some("response.completed" | "response.incomplete") => {
                    return Ok(Some(
                        frame
                            .get_mut("response")
                            .context("Missing final response")?
                            .take(),
                    ));
                }
                Some("response.created" | "response.in_progress") if self.chars == 0 => {
                    crate::live::publish("connected", 0, "");
                }
                Some("response.output_item.added") if frame["item"]["type"] == "function_call" => {
                    crate::live::publish("tool", self.chars, "");
                }
                _ => {}
            }
        }
        Ok(None)
    }
}
fn append(field: &mut Value, delta: &str) -> Result<()> {
    let Value::String(s) = field else {
        anyhow::bail!("Invalid chat fragment")
    };
    s.push_str(delta);
    Ok(())
}

pub async fn read(
    mut response: reqwest::Response,
    public: bool,
    structured: bool,
) -> Result<Value> {
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if !response.status().is_success()
        || !(mime.starts_with("text/event-stream") || mime.starts_with("application/x-ndjson"))
    {
        return Ok(response.json().await?);
    }
    let mut events = Events {
        public,
        structured,
        ..Default::default()
    };
    while let Some(bytes) = tokio::time::timeout(Duration::from_secs(90), response.chunk())
        .await
        .map_err(|_| Failure("timeout"))?
        .map_err(|_| Failure("disconnected"))?
    {
        if let Some(data) = events.accept(&bytes)? {
            return Ok(data);
        }
    }
    if !events.pending.is_empty()
        && let Some(data) = events.accept(b"\n")?
    {
        return Ok(data);
    }
    Err(Failure("disconnected").into())
}

#[test]
fn split_unicode_and_partial_tool_calls() -> Result<()> {
    let mut events = Events {
        public: true,
        ..Default::default()
    };
    let lines = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"하이\"}\r\n\ndata: {\"type\":\"response.function_call_arguments.delta\",\"delta\":\"partial\"}\n\n";
    for b in lines.as_bytes() {
        assert!(events.accept(&[*b])?.is_none());
    }
    assert_eq!(events.text, "하이");
    let final_event=b"data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n";
    assert_eq!(
        events.accept(final_event)?.unwrap()["output"],
        serde_json::json!([])
    );
    Ok(())
}

#[tokio::test]
async fn live_edit_shows_source_before_execution() -> Result<()> {
    let activity = crate::activity::Activity::web(false);
    let root = tempfile::tempdir()?;
    let mut events = Events::default();
    let args=serde_json::json!({"command":"cat > main.rs <<'EOF'\nfn main() { println!(\"안녕!\"); }\nEOF\nls"}).to_string();
    let prefix = args.split_once("EOF\\nls").unwrap().0;
    let delta = serde_json::json!({"type":"response.function_call_arguments.delta","output_index":0,"delta":prefix});
    activity
        .clone()
        .scope(async {
            let data = format!("data: {delta}\n\n");
            for byte in data.as_bytes() {
                assert!(events.accept(&[*byte])?.is_none());
            }
            Ok(())
        })
        .await?;
    assert_eq!(
        activity.source.lock().unwrap().as_ref().unwrap()["code"],
        "fn main() { println!(\"안녕!\"); }\n"
    );
    assert_eq!(
        activity.live.borrow()["draft"]["code"],
        activity.source.lock().unwrap().as_ref().unwrap()["code"]
    );
    assert!(
        activity.timeline.lock().unwrap().snapshot()["steps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(!root.path().join("main.rs").exists());
    Ok(())
}

#[test]
fn fragmented_chat_preserves_tools_and_usage() -> Result<()> {
    let mut events = Events::default();
    let first = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"bash","arguments":"{\"command\":"}}]}}]});
    let second = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"ls\"}"}}]},"finish_reason":"tool_calls"}]});
    for byte in format!("data: {first}\n\ndata: {second}\n\ndata: {{\"choices\":[],\"usage\":{{\"total_tokens\":42}}}}\n\n").bytes(){
        assert!(events.accept(&[byte])?.is_none());
    }
    let result = events.accept(b"data: [DONE]\n")?.unwrap();
    assert_eq!(result["usage"]["total_tokens"], 42);
    assert_eq!(
        crate::provider::response(&result)?["output"][0]["arguments"],
        r#"{"command":"ls"}"#
    );
    assert!(Events::default().accept(b"data: [DONE]\n").is_err());
    Ok(())
}

#[test]
fn local_fragments_are_private_until_complete() -> Result<()> {
    let run = crate::activity::Activity::web(false);
    let mut events = Events {
        structured: true,
        ..Default::default()
    };
    crate::live::NODE.sync_scope((run.live.clone(), "node1".into()), || -> Result<()> {
        let line = json!({"message":{"content":"private arguments"},"done":false});
        assert!(events.accept(format!("{line}\n").as_bytes())?.is_none());
        let snapshot = run.live.borrow();
        assert_eq!(snapshot["node1"].as_ref()["text"], "");
        assert_eq!(snapshot["node1"].as_ref()["chars"], 17);
        drop(snapshot);
        let data = events
            .accept(b"{\"done\":true,\"message\":{\"content\":\"!\"}}\n")?
            .unwrap();
        assert_eq!(data["message"]["content"], "private arguments!");
        Ok(())
    })
}
