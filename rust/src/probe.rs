use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

pub fn matches(input: &str) -> bool {
    matches!(
        input.split_whitespace().next(),
        Some("/service-test" | "/ui-probe")
    )
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

pub fn script(input: &str) -> Result<String> {
    let (mode, params) = input
        .trim()
        .split_once(char::is_whitespace)
        .context("Expected JSON parameters")?;
    let spec: Value = serde_json::from_str(params)?;
    let field = |name: &str| {
        spec[name]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("Expected start, ready and check scripts")
    };
    let check = if mode == "/ui-probe" {
        let steps = spec["steps"].as_array().context("Missing browser steps")?;
        ensure!(
            !steps.is_empty() && steps.len() <= 32,
            "Expected 1 to 32 steps"
        );
        format!(
            "node - {} <<'SUPERCODE_PROBE'\n{}\nSUPERCODE_PROBE\n",
            STANDARD.encode(params),
            include_str!("../scripts/ui-probe.cjs")
        )
    } else {
        field("check")?.to_owned()
    };
    if mode == "/ui-probe" && spec.get("start").is_none() {
        return Ok(check);
    }
    let start = quoted(field("start")?);
    let ready = quoted(field("ready")?);
    Ok(format!(
        r#"set -e
bash --noprofile --norc -c {start} &
pid=$!
cleanup() {{
  kill -TERM "$pid" 2>/dev/null || true
  for i in {{1..10}}; do kill -0 "$pid" 2>/dev/null || break; sleep .05; done
  kill -KILL "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}}
trap cleanup EXIT
for i in {{1..100}}; do
  kill -0 "$pid" 2>/dev/null || {{ echo 'Service exited before readiness' >&2; exit 1; }}
  if bash --noprofile --norc -c {ready} >/dev/null 2>&1; then
    echo 'Service ready'
    bash --noprofile --norc -c {}
    exit $?
  fi
  sleep .1
done
echo 'Service readiness timed out' >&2
exit 124"#,
        quoted(&check)
    ))
}

#[test]
#[cfg(unix)]
fn service_lifecycle_and_failure_propagation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    let cwd = tmp.path().to_str().unwrap();
    for check in ["test -s ready", "exit 23"] {
        let spec = serde_json::json!({"start":"echo $$ > ready; exec sleep 15","ready":"test -s ready","check":check});
        let (status, text) = crate::harness::agent_execute(
            &format!("/service-test {spec}"),
            cwd,
            &scratch,
            Some(std::time::Duration::from_secs(5)),
        )?;
        assert!(text.contains("Service ready"));
        assert_eq!(
            status.code(),
            Some(if check.starts_with("test") { 0 } else { 23 })
        );
        let pid = std::fs::read_to_string(tmp.path().join("ready"))?
            .trim()
            .parse()?;
        assert_eq!(
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
            Err(nix::errno::Errno::ESRCH)
        );
        std::fs::remove_file(tmp.path().join("ready"))?;
    }
    Ok(())
}
