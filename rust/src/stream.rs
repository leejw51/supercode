// Public text and filtered source previews are display only. Raw tool arguments
// and reasoning stay private. Only a terminal response can enter the loop.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::time::Duration;

#[derive(Default)]
struct Events {
    pending: Vec<u8>,
    text: String,
    draft: Option<(u64, crate::code_preview::Draft)>,
}
impl Events {
    fn accept(&mut self, chunk: &[u8]) -> Result<Option<Value>> {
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
            let Some(data) = std::str::from_utf8(&line)?.trim().strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() || data == "[DONE]" {
                continue;
            }
            let frame: Value = serde_json::from_str(data)?;
            match frame["type"].as_str() {
                Some("response.output_text.delta") => {
                    self.text
                        .push_str(frame["delta"].as_str().unwrap_or_default());
                    if self.text.len() > 512 {
                        self.text
                            .drain(..self.text.ceil_char_boundary(self.text.len() - 512));
                    }
                    crate::activity::preview("Writing", &self.text);
                }
                Some("response.function_call_arguments.delta") => {
                    if let (Some(index), Some(delta)) =
                        (frame["output_index"].as_u64(), frame["delta"].as_str())
                    {
                        if self.draft.as_ref().map(|d| d.0) != Some(index) {
                            self.draft = Some((index, Default::default()));
                        }
                        if let Some((_, draft)) = &mut self.draft {
                            draft.delta(delta);
                        }
                    }
                    crate::activity::preview("Preparing Bash", "waiting for complete arguments")
                }
                Some("response.completed" | "response.incomplete" | "response.failed") => {
                    return Ok(Some(
                        frame
                            .get("response")
                            .context("Missing final response")?
                            .clone(),
                    ));
                }
                Some("error") => anyhow::bail!("Provider stream failed. Progress saved."),
                _ => {}
            }
        }
        Ok(None)
    }
}
pub async fn read(mut response: reqwest::Response) -> Result<Value> {
    if !response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.starts_with("text/event-stream"))
    {
        return Ok(response.json().await?);
    }
    let mut events = Events::default();
    while let Some(bytes) = tokio::time::timeout(Duration::from_secs(90), response.chunk())
        .await
        .context("Idle provider stream. Progress saved.")??
    {
        if let Some(data) = events.accept(&bytes)? {
            return Ok(data);
        }
    }
    anyhow::bail!("Provider stream ended before completion. No partial calls executed.")
}

#[test]
fn split_unicode_and_partial_tool_calls() -> Result<()> {
    let mut events = Events::default();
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
    assert!(
        activity.timeline.lock().unwrap().snapshot()["steps"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(!root.path().join("main.rs").exists());
    Ok(())
}
