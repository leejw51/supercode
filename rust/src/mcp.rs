// Local stdio transport. Only an operator-configured executable can start,
// and tool selection and JSON arguments come directly from the user.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

pub fn matches(input: &str) -> bool {
    input.split_whitespace().next() == Some("/mcp")
}

pub async fn run(cwd: &str, input: &str) -> Result<String> {
    let spec = std::env::var("SUPERCODE_MCP_COMMAND")
        .context("Set SUPERCODE_MCP_COMMAND to a JSON array of executable and arguments")?;
    let argv: Vec<String> = serde_json::from_str(&spec)?;
    let result = tokio::time::timeout(Duration::from_secs(30), exchange(cwd, input, &argv))
        .await
        .context("MCP request timed out")??;
    Ok(serde_json::to_string_pretty(&result)?)
}

async fn exchange(cwd: &str, input: &str, argv: &[String]) -> Result<Value> {
    let command = input
        .trim()
        .strip_prefix("/mcp")
        .context("Expected /mcp")?
        .trim();
    let (method, params) = if matches!(command, "list" | "") {
        ("tools/list", json!({}))
    } else {
        let call = command
            .strip_prefix("call ")
            .context("Use /mcp list or /mcp call NAME JSON")?
            .trim();
        let (name, args) = call.split_once(char::is_whitespace).unwrap_or((call, "{}"));
        let args: Value = serde_json::from_str(args)?;
        ensure!(
            !name.is_empty() && args.is_object(),
            "Expected tool name and JSON object"
        );
        ("tools/call", json!({"name":name,"arguments":args}))
    };
    ensure!(
        argv.first()
            .is_some_and(|exe| std::path::Path::new(exe).is_absolute()),
        "MCP executable must use an absolute path"
    );
    let scratch = tempfile::tempdir()?;
    let mut cmd = crate::platform::agent_bash(cwd, scratch.path())?;
    #[cfg(not(target_os = "macos"))]
    cmd.env_clear()
        .env("HOME", scratch.path())
        .env("PATH", std::env::var_os("PATH").unwrap_or_default());
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        cmd.env("SystemRoot", root);
    }
    cmd.current_dir(cwd)
        .args(["-c", r#"exec "$@""#, "mcp"])
        .args(argv)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()?;
    let mut writer = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap()).take(1024 * 1024);
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"supercode","version":env!("CARGO_PKG_VERSION")},"capabilities":{}}});
    let mut result = Value::Null;
    for msg in [
        init,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":method,"params":params}),
    ] {
        writer.write_all(format!("{msg}\n").as_bytes()).await?;
        writer.flush().await?;
        if msg.get("id").is_none() {
            continue;
        }
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await?;
            ensure!(
                line.ends_with('\n'),
                "MCP response incomplete or over 1 MiB"
            );
            let frame: Value = serde_json::from_str(&line)?;
            if frame.get("id").is_none() {
                continue;
            }
            ensure!(
                frame["jsonrpc"] == "2.0" && frame["id"] == msg["id"],
                "Unexpected MCP response"
            );
            ensure!(
                frame.get("error").is_none(),
                "MCP request failed: {}",
                frame["error"]["message"]
            );
            result = frame.get("result").context("Missing MCP result")?.clone();
            if msg["id"] == 1 {
                ensure!(
                    matches!(
                        result["protocolVersion"].as_str(),
                        Some("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")
                    ),
                    "Unsupported MCP version"
                );
            }
            break;
        }
    }
    drop(writer);
    if tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn mcp_stdio_round_trip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let cwd = tmp.path().to_str().unwrap();
        let server = r#"import sys,json,os
assert 'OPENAI_API_KEY' not in os.environ
for line in sys.stdin:
 m=json.loads(line)
 if m['method']=='initialize': result={'protocolVersion':m['params']['protocolVersion'],'capabilities':{'tools':{}}}
 elif m['method']=='notifications/initialized': ready=True;continue
 elif m['method']=='tools/list': assert ready;result={'tools':[{'name':'echo'}]}
 else: assert ready;result=m['params']['arguments']
 print(json.dumps(dict(jsonrpc='2.0',id=m['id'],result=result)),flush=True)"#;
        let args = [
            "/bin/bash".into(),
            "-c".into(),
            "exec python3 -c \"$1\"".into(),
            "test".into(),
            server.into(),
        ];
        assert_eq!(
            exchange(cwd, "/mcp list", &args).await?["tools"][0]["name"],
            "echo"
        );
        assert_eq!(
            exchange(cwd, r#"/mcp call echo {"value":"a b"}"#, &args).await?["value"],
            "a b"
        );
        Ok(())
    }
}
