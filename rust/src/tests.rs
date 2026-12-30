const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

#[tokio::test]
async fn bash_roundtrip_and_resume() -> Result<()> {
    let (api, mock) = scripted_model(vec![
        command(
            "abc",
            r#"cp example.png "$SUPERCODE_SCREENSHOT"; printf hello >&2; exit 7"#,
        ),
        reply("done"),
        reply("ANSWER"),
    ])?;
    let dir = tempfile::tempdir()?;
    let open =
        |resume| store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), resume);
    std::fs::write(
        dir.path().join("example.png"),
        &images::from_web(&json!([PNG]))?[0],
    )?;
    let mut s = open(false)?;
    api.turn(&mut s, "test", &images::from_web(&json!([PNG]))?)
        .await?;
    let requests = mock.join().unwrap()?;
    assert_eq!(requests[0]["tools"][0]["name"], "bash");
    assert!(requests[0].get("include").is_none());
    for (step, index) in [(0, 0), (1, 3)] {
        assert_eq!(
            requests[step]["input"][index]["content"][1]["image_url"],
            format!("data:image/png;base64,{PNG}")
        );
    }
    let result = &requests[1]["input"][2];
    assert_eq!(result["call_id"], "abc");
    assert!(result["output"].as_str().unwrap().ends_with("7\nhello"));
    let found = s.library.search("test", "image", Some(1), 0, 10)?;
    assert_eq!(found["total"], 1);
    assert_eq!(
        s.library
            .record(found["rows"][0]["id"].as_i64().unwrap(), true)?["data"],
        PNG
    );
    assert_eq!(
        s.library.search("hello", "command", None, 0, 10)?["total"],
        1
    );
    assert_eq!(
        s.library.search("hello", "output", None, 0, 10)?["total"],
        1
    );
    assert_eq!(s.library.search("done", "answer", None, 0, 10)?["total"], 1);
    let transcript = dir.path().join("1.jsonl");
    std::fs::remove_file(&transcript)?;
    let expected = s.items.clone();
    drop(s);
    drop(open(false)?);
    assert_eq!(open(true)?.items, expected);
    assert_eq!(std::fs::read_to_string(transcript)?.lines().count(), 4);
    assert!(store::Session::open(dir.path().into(), "other", true).is_err());
    Ok(())
}

#[test]
fn key_precedence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join(".env");
    let global = dir.path().join("global.env");
    let lookup = |key| api_key("OPENAI_API_KEY", key, &project, &global);
    assert_eq!(lookup(None), None);
    std::fs::write(&global, "OPENAI_API_KEY=global")?;
    for contents in [None, Some("OTHER=value"), Some("OPENAI_API_KEY=")] {
        if let Some(text) = contents {
            std::fs::write(&project, text)?;
        }
        assert_eq!(lookup(None).as_deref(), Some("global"));
    }
    std::fs::write(&project, "OPENAI_API_KEY='project'")?;
    assert_eq!(lookup(None).as_deref(), Some("project"));
    assert_eq!(lookup(Some("exported".into())).as_deref(), Some("exported"));
    Ok(())
}

#[test]
fn direct_commands_after_chat() -> Result<()> {
    for cmd in ["ls", "ls -la", "pwd", "git status --short"] {
        assert_eq!(harness::direct(cmd), Some(cmd));
    }
    for prompt in ["hi", "ls and explain", "ls; echo hello", "fix the tests"] {
        assert_eq!(harness::direct(prompt), None);
    }
    assert_eq!(harness::direct("!echo hi | cat"), Some("echo hi | cat"));
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("session-file.txt"), "test")?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    session.items.push(json!({"role":"user","content":"hi"}));
    session
        .items
        .push(json!({"role":"assistant","content":"Hello!"}));
    session.save(0)?;
    assert!(
        harness::run(&mut session, "ls", harness::direct("ls").unwrap())?
            .0
            .success()
    );
    drop(session);
    let saved = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), true)?;
    assert_eq!(saved.items[3]["call_id"], saved.items[4]["call_id"]);
    assert!(
        saved.items[4]["output"]
            .as_str()
            .unwrap()
            .contains("session-file.txt")
    );
    Ok(())
}

#[test]
fn upgrade_v1_and_persist_project_notes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let open = |project| store::Session::open(dir.path().into(), project, false);
    let mut original = open("A")?;
    original
        .items
        .push(json!({"role":"user","content":"original"}));
    original.save(0)?;
    drop(original);
    let db = rusqlite::Connection::open(dir.path().join("history.db"))?;
    db.execute_batch(
        "DROP TRIGGER event_pending; DROP TABLE pending_events; DROP TABLE notes; DROP TABLE records; DROP TABLE record_search; PRAGMA user_version=1;",
    )?;
    let restored = store::Session::open(dir.path().into(), "A", true)?;
    assert_eq!(restored.items[0]["content"], "original");
    assert_eq!(
        restored.library.search("original", "prompt", None, 0, 10)?["total"],
        1
    );
    restored.library.note("design", Some("first\nsecond"))?;
    assert_eq!(open("A")?.library.notes()?["design"], "first\nsecond");
    assert!(open("B")?.library.notes()?.is_empty());
    restored.library.note("design", None)?;
    assert!(restored.library.notes()?.is_empty());
    Ok(())
}

#[test]
fn retain_recent_tool_pairs_and_complete_disk_history() {
    let mut items = vec![json!({"role":"user","content":"work"})];
    for i in 0..18 {
        items.push(json!({"type":"function_call","call_id":i}));
        items.push(json!({"type":"function_call_output","call_id":i,"output":"x".repeat(32000)}));
    }
    let input = harness::context(&items, 96000);
    assert_eq!(input[0]["content"], "work");
    assert_eq!(input.last(), items.last());
    assert!(input[2]["output"].as_str().unwrap().len() < 1200);
    assert_eq!(items[2]["output"].as_str().unwrap().len(), 32000);
}

#[test]
fn command_modes() {
    use clap::CommandFactory;
    cli::Cli::command().debug_assert();
    assert!(
        cli::Cli::try_parse_from(["supercode"])
            .unwrap()
            .command
            .is_none()
    );
    let client =
        cli::Cli::try_parse_from(["supercode", "client", "-i", "mock.png", "inspect"]).unwrap();
    let Some(Mode::Client { input, .. }) = client.command else {
        panic!("missing client")
    };
    assert_eq!(input.image.len(), 1);
    assert_eq!(input.words, ["inspect"]);
    assert!(cli::Cli::try_parse_from(["supercode", "server", "--bind", "not-an-address"]).is_err());
}

#[test]
fn image_roundtrip() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let png = STANDARD.decode(PNG)?;
    let mut msg = capnp::message::Builder::new_default();
    let mut root = msg.init_root::<event_capnp::turn::Builder>();
    root.set_prompt("look");
    root.init_images(1).set(0, &png);
    let mut wire = Vec::new();
    capnp::serialize_packed::write_message(&mut wire, &msg)?;
    let (prompt, blobs) = remote::decode(&wire)?;
    assert_eq!(blobs[0], png);
    let web = images::from_web(&json!([STANDARD.encode(&png)]))?;
    assert_eq!(blobs, web);
    let parts = images::content(&prompt, &blobs)?;
    assert_eq!(parts[0]["text"], "look");
    assert_eq!(parts[1]["type"], "input_image");
    assert_eq!(
        parts[1]["image_url"],
        format!("data:image/png;base64,{}", STANDARD.encode(png))
    );
    assert!(images::validate(&vec![vec![0; 12]]).is_err());
    assert!(images::validate(&vec![blobs[0].clone(); 5]).is_err());
    Ok(())
}

#[test]
fn project_search_and_blob_export() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = library::Library::open(dir.path(), "first")?;
    let other = library::Library::open(dir.path(), "second")?;
    db.note("Build", Some("cargo build"))?;
    db.note("Build", Some("compile again"))?;
    assert_eq!(db.search("cargo", "", None, 0, 10)?["total"], 0);
    assert_eq!(db.search("comp", "note", None, 0, 10)?["total"], 1);
    assert_eq!(other.search("", "", None, 0, 10)?["total"], 0);
    db.note("Build", None)?;
    assert_eq!(db.search("again", "", None, 0, 10)?["total"], 0);
    let image = images::from_web(&json!([PNG]))?;
    let id = db.upload("screen.png", &image[0], "workspace purple")?;
    db.upload("design.md", b"Workspace purple text", "")?;
    db.upload("binary.bin", &[0, 255, 1], "purple")?;
    assert_eq!(
        db.search("purple", "", None, 1, 1)?["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        db.search("purple workspace", "image", None, 0, 10)?["total"],
        1
    );
    assert_eq!(db.search("text", "text", None, 0, 10)?["total"], 1);
    assert_eq!(db.record(id, true)?["data"], PNG);
    assert!(other.record(id, true).is_err());
    assert_eq!(db.dashboard()?["counts"]["file"], 1);
    assert_eq!(db.search("\" OR --", "", None, 0, 20)?["total"], 0);
    let path = dir.path().join("restore.png");
    db.export(id, &path)?;
    assert!(db.export(id, &path).is_err());
    assert_eq!(std::fs::read(path)?, image[0]);
    Ok(())
}

#[test]
fn older_server_changes_indexed_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().into(), "demo", false)?;
    s.items.push(json!({"role":"user","content":"earlier"}));
    s.save(0)?;
    s.library.note("name", Some("old"))?;
    s.library.db.execute_batch("INSERT INTO events SELECT * FROM events LIMIT 1; INSERT OR REPLACE INTO notes VALUES('demo','name','updated');")?;
    for _ in 0..2 {
        let db = library::Library::open(dir.path(), "demo")?;
        assert_eq!(db.search("earlier", "prompt", None, 0, 10)?["total"], 2);
        assert_eq!(db.search("updated", "note", None, 0, 10)?["total"], 1);
        assert_eq!(db.search("old", "note", None, 0, 10)?["total"], 0);
    }
    Ok(())
}

#[test]
fn owner_binding_policy() -> Result<()> {
    use std::net::SocketAddr;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join(".env");
    let local: SocketAddr = "127.0.0.1:8743".parse()?;
    let all: SocketAddr = "0.0.0.0:8743".parse()?;
    assert_eq!(
        network::bind(auth::Auth::new(file.clone())?.has_owner(), None)?,
        local
    );
    assert!(network::bind(false, Some(all)).is_err());
    assert!(network::bind(false, Some("[::]:8743".parse()?)).is_err());
    std::fs::write(
        &file,
        "OWNER_WALLET=0x1234567890123456789012345678901234567890\n",
    )?;
    assert_eq!(
        network::bind(auth::Auth::new(file.clone())?.has_owner(), None)?,
        all
    );
    assert_eq!(network::bind(true, Some(local))?, local);
    std::fs::write(&file, "OWNER_WALLET=invalid\n")?;
    assert!(auth::Auth::new(file).is_err());
    Ok(())
}

#[test]
fn project_guidance_scope() -> Result<()> {
    use std::fs;
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("repo");
    let sub = root.join("src");
    fs::create_dir_all(&sub)?;
    fs::create_dir(root.join(".git"))?;
    fs::write(dir.path().join("AGENTS.md"), "outside")?;
    fs::write(root.join("AGENTS.md"), "root policy")?;
    fs::write(sub.join("AGENTS.md"), "shadowed")?;
    fs::write(sub.join("AGENTS.override.md"), "local rule")?;
    let rules = project::instructions(&sub)?;
    assert!(rules.contains("local rule") && !rules.contains("root policy"));
    assert!(!rules.contains("outside") && !rules.contains("shadowed"));
    assert!(project::mode("/review focus on storage").is_some());
    assert!(project::mode("/plan feature").is_some());
    assert!(project::mode("/planning").is_none());
    Ok(())
}

#[test]
fn compact_only_after_summary() {
    let mut history = vec![
        json!({"role":"user","content":"old"}),
        json!({"role":"user","content":"/compact"}),
    ];
    assert_eq!(harness::context(&history, 96000), history);
    history.push(json!({"type":"message","role":"assistant","content":[{"text":"summary"}]}));
    history.push(json!({"role":"user","content":"next"}));
    let sent = harness::context(&history, 96000);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[1]["content"][0]["text"], "summary");
    assert_eq!(history[0]["content"], "old");
}

#[test]
fn chat_providers_replay_signed_calls_and_images() -> Result<()> {
    for provider in [Provider::Claude, Provider::Gemini, Provider::Grok] {
        assert!(provider.chat() && provider.url().ends_with("/chat/completions"));
        let call = json!({"id":"test","type":"function","function":{"name":"bash","arguments":"{}"},
            "extra_content":{"google":{"thought_signature":"opaque"}}});
        let reply = provider::response(
            &json!({"choices":[{"finish_reason":"tool_calls","message":{"tool_calls":[call]}}]}),
        )?;
        let message = json!({"role":"user","content":[{"type":"input_text","text":"check"},{"type":"input_image","image_url":"data:image/png;base64,test"}]});
        let request = provider::request(
            &json!({"instructions":"test","model":"test","tools":[{"name":"bash","parameters":{}}],
            "input":[message,reply["output"][0],{"type":"function_call_output","call_id":"test","output":"ok"}]}),
        )?;
        assert_eq!(
            request["messages"][1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,test"
        );
        assert_eq!(request["messages"][2]["tool_calls"][0], call);
        assert_eq!(request["messages"][3]["tool_call_id"], "test");
        assert_eq!(request["tools"][0]["function"]["name"], "bash");
        assert!(provider::response(&json!({"choices":[{"finish_reason":"length"}]})).is_err());
    }
    Ok(())
}

#[test]
fn hashtag_scope_and_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = store::Session::open(dir.path().into(), "alpha", false)?.library;
    db.note("architecture", Some("Shared #Data-Base #서울"))?;
    let query = |db: &library::Library, q: &str| db.search(q, "", None, 0, 5);
    let row = &query(&db, "#서울 #data-base shared")?["rows"][0];
    let id = row["id"].as_i64().unwrap();
    db.tag(id, "#review")?;
    db.note("architecture", Some("Updated #Schema"))?;
    assert_eq!(query(&db, "#review #schema")?["total"], 1);
    assert_eq!(query(&db, "#data-base")?["total"], 0);
    let other = library::Library::open(dir.path(), "beta")?;
    assert_eq!(query(&other, "#review")?["total"], 0);
    let all = library::Library::open(dir.path(), "")?;
    assert_eq!(query(&all, "#review")?["rows"][0]["project"], "alpha");
    Ok(())
}

#[test]
fn migrate_legacy_media_and_reopen() -> Result<()> {
    let root = tempfile::tempdir()?;
    let media = images::from_web(&json!([PNG]))?;
    let mut s = store::Session::open(root.path().into(), "test", false)?;
    let item = json!({"role":"user","content":images::content("look",&media)?});
    s.items.push(item.clone());
    s.save(0)?;
    let db = &s.library.db;
    // Simulate records written before external attachment storage.
    db.execute("UPDATE records SET data=? WHERE kind='image'", [&media[0]])?;
    db.execute_batch("ALTER TABLE records DROP COLUMN file_guid; ALTER TABLE records DROP COLUMN file_size; DROP TABLE files; PRAGMA user_version=4;")?;
    let mut msg = capnp::message::Builder::new_default();
    msg.init_root::<event_capnp::event::Builder>()
        .set_item(item.to_string().as_str());
    let mut data = Vec::new();
    capnp::serialize_packed::write_message(&mut data, &msg)?;
    db.execute("UPDATE events SET data=?", [data])?;
    drop(s);
    for _ in 0..2 {
        let s = store::Session::open(root.path().into(), "test", true)?;
        assert_eq!(s.items[0], item);
        assert!(!std::fs::read_to_string(root.path().join("1.jsonl"))?.contains(PNG));
        let id = s.library.db.query_row(
            "SELECT id FROM records WHERE data IS NULL AND file_guid IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(s.library.record(id, true)?["data"], PNG);
    }
    Ok(())
}

#[test]
fn future_schema_rejected_and_failed_migration_rolls_back() -> Result<()> {
    let mut db = rusqlite::Connection::open_in_memory()?;
    {
        let tx = db.transaction()?;
        assert!(store::migrate(&tx, &["CREATE TABLE sample(id)", "invalid sql"]).is_err());
    }
    assert!(db.prepare("SELECT id FROM sample").is_err());
    db.pragma_update(None, "user_version", 999)?;
    let tx = db.transaction()?;
    assert!(store::migrate(&tx, &["CREATE TABLE sample(id)"]).is_err());
    Ok(())
}

pub(crate) fn scripted_model(
    outputs: Vec<Value>,
) -> Result<(Api, thread::JoinHandle<Result<Vec<Value>>>)> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let api = Api {
        provider: Provider::Ollama,
        client: Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()?,
        key: None,
        model: "mock".into(),
        url: format!("http://{}", server.local_addr()?),
        h3: false,
    };
    let mock = thread::spawn(move || {
        let mut requests = vec![];
        for output in outputs {
            let (mut stream, _) = server.accept()?;
            let mut reader = BufReader::new(&stream);
            let len = reader
                .by_ref()
                .lines()
                .map_while(Result::ok)
                .take_while(|s| !s.is_empty())
                .filter_map(|s| {
                    s.to_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse()
                        .ok()
                })
                .last()
                .context("missing length")?;
            let mut body = vec![0; len];
            reader.read_exact(&mut body)?;
            requests.push(serde_json::from_slice(&body)?);
            if let Some(events) = output["mock_sse"].as_array() {
                let response = events
                    .iter()
                    .map(|v| format!("data: {v}\n\n"))
                    .collect::<String>();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
                    response.len()
                )?;
                continue;
            }
            let (status, response) = if output["mock_overflow"] == true {
                (
                    "400 Bad Request",
                    json!({"error":{"code":"context_length_exceeded"}}),
                )
            } else {
                (
                    "200 OK",
                    json!({"status":"completed","usage":{"input_tokens":20,"output_tokens":5},"output":output.get("mock_calls").cloned().unwrap_or_else(||json!([output]))}),
                )
            };
            let response = response.to_string();
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(requests)
    });
    Ok((api, mock))
}
pub(crate) fn reply(text: &str) -> Value {
    json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]})
}
fn command(id: &str, cmd: &str) -> Value {
    step(id, "inspect", cmd)
}
fn step(id: &str, phase: &str, cmd: &str) -> Value {
    json!({"type":"function_call","name":"bash","call_id":id,"arguments":json!({"command":cmd,"phase":phase}).to_string()})
}

#[tokio::test]
async fn incomplete_build_keeps_working_until_verified() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut session = store::Session::open(dir.path().into(), cwd, false)?;
    let (api, mock) = scripted_model(vec![
        reply("Done, here's a Lua snippet"),
        reply("MORE create the actual files"),
        step(
            "write",
            "edit",
            "cat > main.lua <<'EOF'\nunfinished\nEOF\nsed -n '1,260p' main.lua",
        ),
        reply("Done. Start with Enter."),
        reply("DONE write"),
        step("sprites", "artwork", "echo 'sprite = {}' >> main.lua"),
        step("failed", "playtest", "grep -q restart main.lua"),
        reply("Ready"),
        reply("DONE failed"),
        step("fix", "edit", "echo 'function restart() end' >> main.lua"),
        step(
            "verified",
            "playtest",
            "test -s main.lua && grep -q restart main.lua && echo PASS",
        ),
        reply("Restart checked"),
        reply("DONE verified"),
    ])?;
    let answer = api
        .turn(&mut session, "make a game using Lua", &vec![])
        .await?;
    assert_eq!(answer, "Restart checked");
    assert!(std::fs::read_to_string(dir.path().join("main.lua"))?.contains("restart"));
    let requests = mock.join().unwrap()?;
    assert!(
        requests[2]["input"]
            .to_string()
            .contains("create the actual files")
    );
    for (i, r) in requests.iter().enumerate() {
        if [1, 4, 8, 12].contains(&i) {
            assert!(r.get("tools").is_none());
        } else {
            assert_eq!(r["tools"].as_array().unwrap().len(), 1);
            assert_eq!(r["tools"][0]["name"], "bash");
        }
    }
    drop(session);
    let restored = store::Session::open(dir.path().into(), cwd, true)?;
    assert_eq!(restored.items.len(), 12);
    assert_eq!(restored.items.last().unwrap(), &reply("Restart checked"));
    Ok(())
}

#[tokio::test]
async fn checkpoint_survives_resume_with_recent_bash_pairs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    s.items
        .push(json!({"role":"user","content":"Build a playable game"}));
    // The three newest results alone must exceed the budget after older results shrink.
    for i in 0..9 {
        s.items.push(command(&i.to_string(), "echo state"));
        s.items.push(json!({"type":"function_call_output","call_id":i.to_string(),"output":"state".repeat(7000)}));
    }
    let (api, mock) = scripted_model(vec![reply("Game in main.lua. Verify restart.")])?;
    let wire = task::context(&api, &mut s.items).await?;
    let requests = mock.join().unwrap()?;
    assert!(requests[0].get("tools").is_none());
    assert!(
        wire[0]["content"]
            .as_str()
            .unwrap()
            .contains("Verify restart")
    );
    assert_eq!(wire[1], s.items[0]);
    assert_eq!(wire[2]["type"], "function_call");
    assert_eq!(wire.last().unwrap()["call_id"], "8");
    assert!(serde_json::to_vec(&wire)?.len() < 48000);
    s.save(0)?;
    drop(s);
    let mut restored = store::Session::open(dir.path().into(), cwd, true)?;
    assert_eq!(restored.items.len(), 20);
    assert_eq!(task::context(&api, &mut restored.items).await?, wire);
    restored
        .items
        .push(json!({"role":"user","content":"continue"}));
    let next = task::context(&api, &mut restored.items).await?;
    assert_eq!(next[0], wire[0]);
    assert_eq!(next.last().unwrap()["content"], "continue");
    Ok(())
}

#[test]
fn generated_assets_are_local_unique_and_validated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let first = generation::save(dir.path(), &json!({"data":[{"b64_json":PNG}]}))?;
    let second = generation::save(
        dir.path(),
        &json!({"candidates":[{"content":{"parts":[{"text":"ok"},{"inlineData":{"data":PNG}}]}}]}),
    )?;
    assert_ne!(first, second);
    assert_eq!(
        images::read(&dir.path().join(first))?,
        images::read(&dir.path().join(second))?
    );
    assert!(generation::save(dir.path(), &json!({"data":[{"b64_json":"YWJj"}]})).is_err());
    assert!(!generation::supported(Provider::Ollama));
    Ok(())
}

#[tokio::test]
async fn followup_resumes_without_replaying_an_incomplete_call() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    s.items.extend([
        json!({"role":"user","content":"make a game"}),
        reply("Only a sketch"),
    ]);
    s.save(0)?;
    let (api, mock) = scripted_model(vec![
        reply(""),
        reply("Done"),
        reply("MORE missing game"),
        step("art", "artwork", "echo sprite > art"),
        step("check", "playtest", "test -s art && echo PASS"),
        reply("Verified"),
        reply("DONE check"),
    ])?;
    assert_eq!(api.turn(&mut s, "계속", &vec![]).await?, "Verified");
    let requests = mock.join().unwrap()?;
    assert_eq!(requests[3]["input"][0]["content"], "make a game");
    assert_eq!(requests[3]["input"][2]["content"], "계속");
    assert_eq!(s.items.len(), 8);
    Ok(())
}

#[tokio::test]
async fn rust_make_project_recovers_from_cargo_suggestion() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    std::fs::write(
        dir.path().join("Makefile"),
        "# built with rustc\nrun:\n\t@cat main.rs\ntest:\n\t@test -s main.rs\n",
    )?;
    let mut session = store::Session::open(dir.path().into(), cwd, false)?;
    let (api, mock) = scripted_model(vec![
        step("edit", "edit", "echo 'fn main() {}' > main.rs"),
        step("wrong", "verify", "cargo test"),
        step("correct", "verify", "make test && make"),
        reply("Verified"),
        reply("DONE"),
    ])?;
    api.turn(&mut session, "run hello world in rust", &vec![])
        .await?;
    mock.join().unwrap()?;
    assert!(
        session.items[5]["arguments"]
            .as_str()
            .unwrap()
            .contains("make test && make")
    );
    assert!(
        session.items[6]["output"]
            .as_str()
            .unwrap()
            .contains("fn main()")
    );
    Ok(())
}

#[test]
fn mixed_make_probe_requests_a_standalone_check() -> Result<()> {
    let mut task = task::Task::new("run a Rust program", &[]);
    task.command("sed -n l Makefile; make; echo status")?;
    task.result("mixed", "verify", true, "Hello, world!", false);
    let mut input = vec![];
    task.feedback(&mut input);
    assert!(
        input[0]["content"]
            .as_str()
            .unwrap()
            .contains("standalone check")
    );
    assert!(task.needs_standalone_check());
    task.command("make test && make")?;
    task.result("clean", "verify", true, "Hello, world!", false);
    assert!(task.has_verification());
    assert!(!task.needs_standalone_check());
    Ok(())
}

#[test]
fn alternating_bash_loop_stops_and_accepts_a_new_approach() -> Result<()> {
    let mut task = task::Task::new("write a Rust program", &[]);
    for _ in 0..3 {
        assert!(task.command("cargo test")?);
        task.result(
            "check",
            "verify",
            false,
            "could not find `Cargo.toml`",
            false,
        );
        let mut input = vec![];
        task.feedback(&mut input);
        assert!(
            input[0]["content"]
                .as_str()
                .unwrap()
                .contains("no manifest")
        );
        assert!(task.command("cat main.rs")?);
    }
    assert!(!task.command("cargo test")?);
    assert!(task.command("make test")?);
    Ok(())
}

#[tokio::test]
async fn repeated_success_requests_review_and_resumes_for_a_real_gap() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        step("edit", "edit", "echo hello > result"),
        step("check", "verify", "test -s result"),
        step("again", "verify", "test -f result"),
        reply("Created result"),
        reply("MORE Check the contents"),
        step(
            "contents",
            "verify",
            "test -s result && grep -qx hello result",
        ),
        reply("Verified contents"),
        reply("DONE"),
    ])?;
    assert_eq!(
        api.turn(&mut session, "write hello in result", &vec![])
            .await?,
        "Verified contents"
    );
    let requests = mock.join().unwrap()?;
    assert!(requests[3].get("tools").is_none());
    assert!(requests[5].get("tools").is_some());
    Ok(())
}

#[tokio::test]
async fn repeated_bash_does_not_leave_orphaned_calls() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let mut steps: Vec<_> = (0..4).map(|i| command(&i.to_string(), "false")).collect();
    steps.extend([
        step("edit", "edit", "echo fixed > result"),
        step("check", "verify", "test -s result"),
        reply("Fixed"),
        reply("DONE"),
    ]);
    let (api, mock) = scripted_model(steps)?;
    assert_eq!(api.turn(&mut s, "fix it", &vec![]).await?, "Fixed");
    assert_eq!(s.items.len(), 14);
    assert!(
        s.items[8]["output"]
            .as_str()
            .unwrap()
            .contains("Repeated command skipped")
    );
    for pair in s.items[1..13].as_chunks::<2>().0 {
        assert_eq!(pair[0]["call_id"], pair[1]["call_id"]);
    }
    mock.join().unwrap()?;
    Ok(())
}

#[tokio::test]
async fn love_requires_art_and_a_fresh_playtest() -> Result<()> {
    let prompt = "write love2d game";
    let mut task = task::Task::new(prompt, &[]);
    let (api, mock) = scripted_model(vec![
        reply("DONE write"),
        reply("ANSWER"),
        reply("DONE dump"),
        reply("DONE live"),
        reply("DONE live"),
        reply("DONE fixed"),
    ])?;
    for (cmd, phase, id, output, repeat) in [
        (
            "cat > main.lua <<'EOF'\nreturn {}\nEOF\nsed -n '1,260p' main.lua",
            "edit",
            "write",
            "print source",
            true,
        ),
        ("draw-sprites", "artwork", "assets", "created", true),
        ("sed -n '1,260p' main.lua", "playtest", "dump", "PASS", true),
        (
            "love /tmp/probe",
            "playtest",
            "live",
            "PASS movement, shooting",
            false,
        ),
        ("patch main.lua", "edit", "change", "", true),
        (
            "love /tmp/probe",
            "playtest",
            "fixed",
            "PASS movement, shooting",
            false,
        ),
    ] {
        task.command(cmd)?;
        task.result(id, phase, true, output, false);
        assert_eq!(task.retry(&api, prompt, &[], "Done").await?, repeat);
    }
    mock.join().unwrap()?;
    Ok(())
}

#[tokio::test]
async fn cancel_waiting_provider_preserves_saved_turn() -> Result<()> {
    let server = TcpListener::bind("127.0.0.1:0")?;
    let api = Api {
        provider: Provider::Ollama,
        client: Client::builder().no_proxy().build()?,
        key: None,
        model: "mock".into(),
        url: format!("http://{}", server.local_addr()?),
        h3: false,
    };
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut session = store::Session::open(dir.path().into(), cwd, false)?;
    let run = activity::Activity::new(false);
    let other = activity::Activity::new(false);
    let cancel = run.clone();
    let worker = thread::spawn(move || -> Result<()> {
        let (mut socket, _) = server.accept()?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        socket.read_exact(&mut [0; 1])?;
        cancel.cancel();
        let mut buf = Vec::new();
        let _ = socket.read_to_end(&mut buf);
        Ok(())
    });
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        run.scope(api.turn(&mut session, "fix controls", &vec![])),
    )
    .await?;
    assert_eq!(result.unwrap_err().to_string(), "Cancelled");
    assert!(!other.stop.is_cancelled());
    worker.join().unwrap()?;
    drop(session);
    let saved = store::Session::open(dir.path().into(), cwd, true)?;
    assert_eq!(saved.items[0]["content"], "fix controls");
    Ok(())
}

#[test]
fn continue_reads_saved_checklist() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    let mut call = step("edit", "edit", "touch main.lua");
    call["arguments"]=json!(json!({"phase":"edit","summary":"Add controls","command":"touch main.lua","remaining":["test arrow keys","test restart"]}).to_string());
    s.items.extend([
        json!({"role":"user","content":"build a love2d game"}),
        call,
        json!({"type":"function_call_output","call_id":"edit","output":"exit status: 0\n"}),
    ]);
    s.save(0)?;
    drop(s);
    let saved = store::Session::open(dir.path().into(), cwd, true)?;
    let mut task = task::Task::new("continue", &saved.items);
    let mut input = vec![];
    task.feedback(&mut input);
    assert!(
        input[0]["content"]
            .as_str()
            .unwrap()
            .contains("test arrow keys")
    );
    assert!(task.progress().contains("remaining checklist"));
    Ok(())
}

// The model is scripted, but the files, failing reproduction, patch, and
// behavioral tests are real. An old checklist must not veto a passing test.
#[tokio::test]
async fn coding_agent_repairs_existing_project_and_stops() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    std::fs::write(
        dir.path().join("motion.py"),
        "def move(x, step): return x - step\n",
    )?;
    std::fs::write(dir.path().join("notes.txt"), "keep this edit\n")?;
    let test =
        "python3 -c 'from motion import move; assert move(100,4)==104; assert move(7,-1)==6'";
    let mut passed = step("fixed", "verify", test);
    passed["arguments"]=json!(json!({"command":test,"phase":"verify","summary":"Run movement checks","remaining":["rerun movement checks"]}).to_string());
    let (api, mock) = scripted_model(vec![
        step("read", "inspect", "cat motion.py"),
        step("fail", "verify", test),
        step(
            "patch",
            "edit",
            "printf 'def move(x, step): return x + step  \\n' > motion.py",
        ),
        passed,
        reply("Fixed movement in motion.py. Both assertions passed."),
        reply("DONE"),
    ])?;
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    let answer = api
        .turn(&mut s, "Fix moving right in motion.py", &vec![])
        .await?;
    let requests = mock.join().unwrap()?;
    assert_eq!(requests.len(), 6);
    assert!(requests[2]["input"].to_string().contains("AssertionError"));
    assert_eq!(s.items[8]["output"], "exit status: 0\n");
    assert!(answer.contains("Both assertions passed"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("notes.txt"))?,
        "keep this edit\n"
    );
    assert!(harness::bash(test, cwd)?.0.success());
    Ok(())
}

// Same sequence as the observed LÖVE session, with no private transcript data.
#[tokio::test]
async fn passing_runtime_recheck_survives_phase_change_and_inspection() -> Result<()> {
    let goal = "make a love2d game";
    let mut task = task::Task::new(goal, &[]);
    for (phase, cmd, success, output) in [
        ("edit", "write-source", true, ""),
        ("artwork", "draw-sprites", true, ""),
        ("playtest", "love /tmp/probe", false, "timeout"),
        ("debug", "inspect-probe", true, ""),
        (
            "verify",
            "love /tmp/probe",
            true,
            "PASS controls, movement and restart",
        ),
        ("inspect", "git status", false, "outside git"),
    ] {
        task.command(cmd)?;
        task.result(phase, phase, success, output, false);
    }
    let (api, mock) = scripted_model(vec![reply("DONE verify")])?;
    assert!(!task.retry(&api, goal, &[], "Controls tested").await?);
    mock.join().unwrap()?;
    Ok(())
}

#[tokio::test]
async fn malformed_bash_input_is_repaired_before_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut session = store::Session::open(dir.path().into(), cwd, false)?;
    let mut broken = command("bad", "touch unexpected");
    broken["arguments"] = json!(r#"{"command":"touch unexpected""#);
    let (api, mock) = scripted_model(vec![
        broken,
        command("good", "printf recovery"),
        reply("recovery"),
        reply("ANSWER"),
    ])?;
    assert_eq!(
        api.turn(&mut session, "Print recovery", &vec![]).await?,
        "recovery"
    );
    let requests = mock.join().unwrap()?;
    let replay = &requests[1]["input"];
    assert_eq!(replay[1]["arguments"], "{}");
    assert_eq!(replay[2]["call_id"], "bad");
    assert!(
        replay[2]["output"]
            .as_str()
            .unwrap()
            .contains("Invalid tool arguments")
    );
    assert!(!dir.path().join("unexpected").exists());
    assert_eq!(session.items[4]["output"], "exit status: 0\nrecovery");
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn agent_cannot_read_siblings_or_follow_external_links() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let work = dir.path().join("work");
    std::fs::create_dir(&work)?;
    std::fs::write(dir.path().join("outside"), "sentinel")?;
    std::os::unix::fs::symlink("../outside", work.join("link"))?;
    let scratch = tempfile::tempdir()?;
    let run = |cmd| harness::agent_execute(cmd, work.to_str().unwrap(), &scratch, None);
    for cmd in [
        "cat ../outside",
        "cat link",
        "ls ..",
        "echo changed > ../outside",
        "python3 -c 'print(open(\"../outside\").read())'",
    ] {
        let (status, output) = run(cmd)?;
        assert!(!status.success() && !output.contains("sentinel"), "{cmd}");
    }
    let (status, output) = run("echo hello > local && cat local")?;
    assert!(status.success());
    assert_eq!(output, "hello\n");
    Ok(())
}

#[test]
fn stalled_inspection_returns_control_to_agent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    let start = std::time::Instant::now();
    let (status, text) = harness::agent_execute(
        "exec sleep 20",
        dir.path().to_str().unwrap(),
        &scratch,
        Some(Duration::from_millis(200)),
    )?;
    assert!(!status.success() && text.contains("timed out"));
    assert!(start.elapsed() < Duration::from_secs(5));
    Ok(())
}

// Real provider and real Bash. No starter files, mock replies or supplied implementation.
#[tokio::test]
#[ignore = "billable OpenAI request, executes generated Rust code"]
async fn live_rust_phonebook() -> Result<()> {
    exercise_phonebook(Provider::Openai).await
}

#[tokio::test]
#[ignore = "requires a running local Ollama server and an installed local model"]
async fn ollama_rust_phonebook() -> Result<()> {
    exercise_phonebook(Provider::Ollama).await
}

async fn exercise_phonebook(provider: Provider) -> Result<()> {
    ensure!(
        env::var_os("CI").is_none() && env::var_os("GITHUB_ACTIONS").is_none(),
        "Live tests disabled in CI"
    );
    // Keep the fixture inside the approved checkout but outside the backend
    // Cargo workspace. Cargo otherwise walks up and tries to load a denied config.
    let dir = tempfile::Builder::new()
        .prefix(".supercode-test-")
        .tempdir_in(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .context("workspace root")?,
        )?;
    let work = dir.path().join("phonebook");
    std::fs::create_dir(&work)?;
    let cwd = work.to_str().unwrap();
    let mut session = store::Session::open(dir.path().join("history"), cwd, false)?;
    let mut api = Api::connect(provider).await?;
    if provider == Provider::Ollama {
        let model = env::var("OLLAMA_MODEL").unwrap_or_else(|_| "muse-glimmer-1.5:30b".to_owned());
        ensure!(
            matches!(
                model.as_str(),
                "muse-glimmer-1.5:30b" | "inkling-2-mini:26b-a5b-nvfp4" | "qwen3:1.7b"
            ),
            "Specify an installed local test model"
        );
        eprintln!("Local acceptance model: {model}");
        api.model = model;
    }
    let prompt = "Write a simple phonebook using Rust. Create a Cargo project here using only std. Support CLI arguments add NAME NUMBER, get NAME, remove NAME. Persist in this directory. get prints only the number or NOT_FOUND. Write and run tests.";
    let start = std::time::Instant::now();
    tokio::time::timeout(
        Duration::from_secs(if provider == Provider::Ollama {
            900
        } else {
            180
        }),
        api.turn(&mut session, prompt, &vec![]),
    )
    .await??;
    let calls = session
        .items
        .iter()
        .filter(|i| i["type"] == "function_call")
        .count();
    eprintln!(
        "Agent finished in {:?} with {calls} Bash calls",
        start.elapsed()
    );
    assert!(work.join("Cargo.toml").is_file() && work.join("src/main.rs").is_file());
    assert!(
        session
            .items
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["output"].as_str().is_some_and(
                    |out| out.starts_with("exit status: 0") && out.contains("test result: ok.")
                )),
        "Agent did not run a passing test suite"
    );
    let scratch = tempfile::tempdir()?;
    let run = |cmd: &str| -> Result<String> {
        let (status, output) =
            harness::agent_execute(cmd, cwd, &scratch, Some(Duration::from_secs(30)))?;
        ensure!(status.success(), "Independent check failed: {cmd}");
        Ok(output)
    };
    for target in ["run", "start", "end", "test"] {
        run(&format!("make -n {target}"))?;
    }
    run("make test")?;
    let tests = run("cargo test --offline --quiet")?;
    assert!(
        tests
            .lines()
            .any(|line| line.starts_with("test result: ok.") && !line.contains(" 0 passed;"))
    );
    let cli = |args: &str| run(&format!("cargo run --offline --quiet -- {args}"));
    cli("add 'Kim Min' 01001234567")?;
    cli("add Lee 023456789")?;
    assert_eq!(cli("get 'Kim Min'")?.trim(), "01001234567");
    cli("remove 'Kim Min'")?;
    assert_eq!(cli("get 'Kim Min'")?.trim(), "NOT_FOUND");
    assert_eq!(cli("get Lee")?.trim(), "023456789");
    Ok(())
}

#[tokio::test]
async fn interrupted_turn_restores_goal_progress_and_usage() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let open = |resume| store::Session::open(dir.path().into(), cwd, resume);
    let mut session = open(false)?;
    let (log, _) = journal::Journal::open(&session, false)?;
    let goal = "Implement a simple counter";
    session.items.push(json!({"role":"user","content":goal}));
    session.save(0)?;
    journal::CURRENT
        .scope(log, async {
            usage::report(
                &json!({"usage":{"input_tokens":50,"output_tokens":10}}),
                Some("gpt-5.4-mini"),
                None,
            )?;
            journal::record(
                "started",
                json!({"call":"pending","phase":"edit","summary":"Append one entry"}),
            )
        })
        .await?;
    std::fs::write(dir.path().join("counter"), "one\n")?;
    drop(session);
    let mut recovered = open(true)?;
    let pending = journal::progress(&recovered)?;
    assert!(pending.contains("Interrupted") && pending.contains("Append one entry"));
    let (api, worker) = scripted_model(vec![
        step("verify", "verify", "test $(wc -l < counter) -eq 1"),
        reply("Saved once"),
        reply("DONE"),
    ])?;
    let run = activity::Activity::new(false);
    run.clone()
        .scope(api.turn(&mut recovered, "계속", &vec![]))
        .await?;
    let req = worker.join().unwrap()?;
    let input = req[0]["input"].to_string();
    assert!(
        input.contains(goal)
            && input.contains("Append one entry")
            && input.contains("Never blindly repeat")
    );
    assert!(run.usage().contains("API #4") && run.usage().contains("task 135"));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("counter"))?,
        "one\n"
    );
    let last: String = recovered.library.db.query_row(
        "SELECT kind FROM agent_progress ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(last, "done");
    Ok(())
}

#[test]
fn make_defaults_respect_user_overrides() -> Result<()> {
    let remote = harness::instructions(
        Provider::Ollama,
        "ssh://private",
        crate::executor::Capabilities::ISOLATED,
    )?;
    assert!(remote.contains("Choose tools, commands"));
    for unavailable in [
        "$SUPERCODE",
        "/service-test",
        "/ui-probe",
        "ssh://private",
        "returned temporary log",
    ] {
        assert!(!remote.contains(unavailable), "{unavailable}");
    }
    let prompt = harness::instructions(Provider::Openai, ".", crate::executor::Capabilities::HOST)?;
    for instructions in [&prompt, &remote] {
        assert!(instructions.contains("implement the UI in Rust too"));
        assert!(instructions.contains("Keep TLS verification enabled"));
    }
    for name in [
        "make run",
        "make start",
        "make end",
        "make test",
        "Explicit user instructions always take precedence",
    ] {
        assert!(prompt.contains(name));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn agent_runs_make_in_working_folder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let scratch = tempfile::tempdir()?;
    std::fs::write(dir.path().join("Makefile"), "test:\n\t@echo tested\n")?;
    let (status, out) = harness::agent_execute(
        "make test",
        dir.path().to_str().unwrap(),
        &scratch,
        Some(Duration::from_secs(10)),
    )?;
    assert!(status.success() && out.contains("tested"), "{out}");
    Ok(())
}

#[tokio::test]
async fn overflow_recovers_and_fixes_rust_without_replaying_the_edit() -> Result<()> {
    let root = tempfile::tempdir()?;
    let work = root.path().join("work");
    std::fs::create_dir(&work)?;
    let cwd = work.to_str().unwrap();
    let mut s = store::Session::open(root.path().join("history"), cwd, false)?;
    let test = "rustc --test counter.rs -o counter_test && ./counter_test";
    let (api, worker) = scripted_model(vec![
        step(
            "seed",
            "edit",
            r#"echo once >> edits
echo 'fn next(n:i32)->i32{n-1} #[test] fn increments(){assert_eq!(next(2),3)}' > counter.rs
printf '%030000d' 1; echo seeded"#,
        ),
        json!({"mock_overflow":true}),
        step("regression", "verify", test),
        reply("All done"),
        reply("DONE"),
        step(
            "repair",
            "edit",
            "test ! -e counter.rs.bak && sed -i.bak 's/n-1/n+1/' counter.rs",
        ),
        step("pass", "verify", test),
        reply("Fixed and tested"),
        reply("DONE"),
    ])?;
    let goal = "Implement a Rust counter that increments";
    assert_eq!(api.turn(&mut s, goal, &vec![]).await?, "Fixed and tested");
    let req = worker.join().unwrap()?;
    assert!(req[2]["input"].to_string().len() < req[1]["input"].to_string().len());
    assert!(req[2]["input"].to_string().contains("seeded"));
    assert!(req[2]["input"].to_string().contains(goal));
    assert!(req[3]["input"].to_string().contains("FAILED"));
    assert!(req[7]["input"].to_string().contains("1 passed"));
    assert!(std::fs::read_to_string(work.join("counter.rs.bak"))?.contains("n-1"));
    assert_eq!(std::fs::read_to_string(work.join("edits"))?, "once\n");
    let saved = journal::progress(&s)?;
    assert!(
        saved.contains("Complete")
            && saved.contains("3 steps passed")
            && saved.contains("1 failed"),
        "{saved}"
    );
    Ok(())
}

#[test]
fn long_output_keeps_private_log_for_later_bash_steps() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let scratch = tempfile::tempdir()?;
    let (status, preview) = harness::agent_execute(
        "echo begin; printf '%020000d' 1; echo secret_middle; printf '%030000d' 1; echo end",
        cwd,
        &scratch,
        None,
    )?;
    assert!(status.success() && preview.starts_with("begin") && preview.ends_with("end\n"));
    assert!(!preview.contains("secret_middle"));
    let file = preview
        .split_once("Full output for this turn: ")
        .unwrap()
        .1
        .split_once("]\n")
        .unwrap()
        .0;
    let path = std::path::PathBuf::from(file);
    assert!(path.starts_with(scratch.path()));
    assert!(
        harness::agent_execute(
            &format!("grep -q secret_middle '{}'", file.replace('\'', "'\\''")),
            cwd,
            &scratch,
            None
        )?
        .0
        .success()
    );
    drop(scratch);
    assert!(!path.exists());
    Ok(())
}

#[test]
fn local_skill_catalog_is_scoped_and_lazy() -> Result<()> {
    let root = tempfile::tempdir()?;
    let work = root.path().join("app");
    for base in [&work, root.path()] {
        let folder =
            base.join(".agents/skills")
                .join(if base == work { "lint" } else { "outside" });
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("SKILL.md"), "unloaded body")?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        root.path().join(".agents/skills/outside"),
        work.join(".agents/skills/linked"),
    )?;
    let guidance = project::instructions(&work)?;
    assert!(guidance.contains(".agents/skills/lint/SKILL.md"));
    for word in ["linked", "outside", "unloaded body"] {
        assert!(!guidance.contains(word));
    }
    Ok(())
}

#[tokio::test]
async fn private_checkpoint_undo_redo_and_conflict() -> Result<()> {
    use std::{fs, process::Command};
    let root = tempfile::tempdir()?;
    let work = root.path().join("app");
    fs::create_dir(&work)?;
    let git = |args: &[&str]| -> Result<Vec<u8>> {
        let result = Command::new("git").args(args).current_dir(&work).output()?;
        ensure!(result.status.success(), "git error");
        Ok(result.stdout)
    };
    git(&["init", "-q"])?;
    fs::write(work.join("src.txt"), "staged")?;
    git(&["add", "src.txt"])?;
    let index = git(&["ls-files", "--stage"])?;
    fs::write(work.join("src.txt"), "user edit")?;
    fs::write(work.join(".env"), "dummy")?;
    let mut s = store::Session::open(root.path().join("db"), work.to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        step(
            "a",
            "edit",
            "echo changed > src.txt; echo new > 'other test.txt'",
        ),
        step("b", "verify", "test -s 'other test.txt'"),
        reply("Done"),
        reply("DONE"),
    ])?;
    let activity = activity::Activity::web(false);
    activity
        .clone()
        .scope(api.turn(&mut s, "update src.txt", &vec![]))
        .await?;
    let trace = activity.timeline.lock().unwrap().snapshot();
    assert_eq!(trace["steps"][0]["state"], "done");
    assert_eq!(trace["steps"][0]["kind"], "edit");
    let patch = trace["patches"][0].as_str().context("no web diff")?;
    assert!(patch.contains("-user edit") && patch.contains("+changed"));
    assert!(!patch.contains(".env"));
    mock.join().unwrap()?;
    fs::write(work.join(".env"), "other dummy")?;
    fs::write(work.join("unrelated.txt"), "preserve")?;
    let undo = activity::Activity::web(false);
    activity::CURRENT.sync_scope(undo.clone(), || checkpoint::local(&s, "/undo").unwrap())?;
    let undone = undo.timeline.lock().unwrap().snapshot();
    assert_eq!(undone["steps"][0]["changes"][0]["action"], "delete");
    assert_eq!(undone["steps"][0]["changes"][0]["path"], "other test.txt");
    assert_eq!(fs::read_to_string(work.join("unrelated.txt"))?, "preserve");
    assert_eq!(fs::read_to_string(work.join("src.txt"))?, "user edit");
    assert!(!work.join("other test.txt").exists());
    assert_eq!(fs::read_to_string(work.join(".env"))?, "other dummy");
    checkpoint::local(&s, "/redo").unwrap()?;
    assert!(work.join("other test.txt").exists());
    fs::write(work.join("src.txt"), "new user change")?;
    assert!(checkpoint::local(&s, "/undo").unwrap().is_err());
    assert_eq!(fs::read_to_string(work.join("src.txt"))?, "new user change");
    let list = checkpoint::local(&s, "/checkpoints").unwrap()?;
    let id = list.lines().nth(1).unwrap();
    let preview =
        checkpoint::local(&s, &format!("/checkpoint-diff {id} other test.txt")).unwrap()?;
    assert!(preview.contains("+new") && !preview.contains("src.txt"));
    checkpoint::local(&s, &format!("/undo {id} other test.txt")).unwrap()?;
    assert!(!work.join("other test.txt").exists());
    assert_eq!(fs::read_to_string(work.join("src.txt"))?, "new user change");
    assert_eq!(git(&["ls-files", "--stage"])?, index);
    Ok(())
}

#[tokio::test]
async fn parallel_reviewers_return_to_single_editor() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut session =
        store::Session::open(root.path().into(), root.path().to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        reply("Design note"),
        reply("Testing note"),
        step("a", "edit", "echo edited > file"),
        step("b", "verify", "test -s file"),
        reply("Done"),
        reply("DONE"),
    ])?;
    api.turn(&mut session, "/team write file", &vec![]).await?;
    let requests = mock.join().unwrap()?;
    assert!(requests[..2].iter().all(|v| v.get("tools").is_none()));
    for expected in ["Design note", "Testing note"] {
        assert!(requests[2]["input"].to_string().contains(expected));
    }
    assert_eq!(
        session
            .items
            .iter()
            .filter(|v| v["type"] == "function_call")
            .count(),
        2
    );
    Ok(())
}

#[tokio::test]
async fn request_and_dollar_limits_survive_resume() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let (log, _) = journal::Journal::open(&session, false)?;
    session.items.push(json!({"role":"user","content":"test"}));
    session.save(0)?;
    let model = Some("gpt-5.4-mini");
    assert!(log.reserve(None, Some(0.), model).is_err());
    assert!(log.reserve(None, Some(0.1), Some("unknown")).is_err());
    log.reserve(Some(1), Some(0.1), model)?;
    journal::CURRENT
        .scope(log, async {
            usage::report(
                &json!({"usage":{"input_tokens":10000,"output_tokens":10}}),
                model,
                None,
            )
        })
        .await?;
    let (log, _) = journal::Journal::open(&session, true)?;
    assert!(log.reserve(Some(1), None, model).is_err());
    assert!(log.reserve(None, Some(0.001), model).is_err());
    log.reserve(Some(2), Some(0.1), model)?;
    Ok(())
}

#[test]
fn replan_once_per_failure_cluster() -> Result<()> {
    let mut task = task::Task::new("fix the unit tests", &[]);
    for i in 0..6 {
        task.command(&format!("make test CASE={i}"))?;
        task.result("id", "verify", false, "error", false);
        task.replan()?;
        let mut feedback = vec![];
        task.feedback(&mut feedback);
        assert_eq!(feedback.len(), usize::from(i == 2 || i == 5));
        task.replan()?;
        task.feedback(&mut feedback);
        assert!(feedback.len() <= 1);
    }
    Ok(())
}

#[test]
fn browser_command_uses_project_tests_without_downloading() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    std::fs::write(
        dir.path().join("Makefile"),
        "test-browser:\n\t@echo browser-ok\n",
    )?;
    let cmd = harness::direct("/ui-test").unwrap();
    let (exit, text) = harness::run(&mut session, "/ui-test", cmd)?;
    assert!(exit.success() && text.contains("browser-ok"), "{text}");
    Ok(())
}

#[tokio::test]
async fn pinned_goal_survives_other_turn_and_dashboard_recovers_totals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let open = |resume| store::Session::open(dir.path().into(), cwd, resume);
    let mut s = open(false)?;
    let (api, mock) = scripted_model(vec![
        step("once", "edit", "echo one >> counter"),
        reply("Need a check"),
        reply("BLOCKED waiting for approval"),
        reply("Hello"),
        reply("Done"),
        reply("DONE"),
        step("verify", "verify", "test $(wc -l < counter) -eq 1"),
        reply("Verified"),
        reply("DONE"),
    ])?;
    let objective = "/goal Implement counter";
    api.turn(&mut s, objective, &vec![]).await?;
    assert!(checkpoint::local(&s, "/goal").unwrap()?.contains("Paused"));
    assert!(api.turn(&mut s, "/goal other", &vec![]).await.is_err());
    api.turn(&mut s, "Hi", &vec![]).await?;
    drop(s);
    let mut s = open(true)?;
    assert_eq!(api.turn(&mut s, "/goal resume", &vec![]).await?, "Verified");
    let requests = mock.join().unwrap()?;
    assert!(
        requests[4]["input"]
            .to_string()
            .contains("Implement counter")
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("counter"))?,
        "one\n"
    );
    let totals = usage::dashboard(&s.library.db, s.id, cwd)?;
    assert_eq!(totals["tokens"], 200);
    assert_eq!(totals["input"], 160);
    assert_eq!(totals["output"], 40);
    assert_eq!(totals["calls"], 8);
    assert!(totals["cost"].as_str().unwrap().contains("USD 0.000000"));
    assert!(usage::dashboard(&s.library.db, s.id, "different")?.is_null());
    assert!(usage::dashboard(&s.library.db, s.id + 1, cwd)?.is_null());
    assert!(
        checkpoint::local(&s, "/goal status")
            .unwrap()?
            .contains("Complete")
    );
    assert!(api.turn(&mut s, "/goal resume", &vec![]).await.is_err());
    checkpoint::local(&s, "/goal clear").unwrap()?;
    assert!(journal::pinned(&s)?.is_none());
    Ok(())
}

#[tokio::test]
async fn recovery_rejects_duplicate_ids_and_ambiguous_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut session = store::Session::open(dir.path().into(), cwd, false)?;
    let (log, _) = journal::Journal::open(&session, false)?;
    session
        .items
        .push(json!({"role":"user","content":"Fix the counter"}));
    session.save(0)?;
    journal::CURRENT
        .scope(log, async {
            assert!(journal::claim(
                "first",
                "edit",
                "echo one >> counter",
                &json!({})
            )?);
            std::fs::write(dir.path().join("counter"), "one\n")?;
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    drop(session);
    let mut session = store::Session::open(dir.path().into(), cwd, true)?;
    let (api, mock) = scripted_model(vec![
        step("first", "edit", "echo other >> counter"),
        step("retry", "edit", "echo one >> counter"),
        step("check", "verify", "test $(wc -l < counter) -eq 1"),
        reply("Checked after interruption"),
        reply("DONE"),
    ])?;
    api.turn(&mut session, "continue", &vec![]).await?;
    let requests = mock.join().unwrap()?;
    assert!(
        requests[2]["input"]
            .to_string()
            .contains("Skipped duplicate")
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("counter"))?,
        "one\n"
    );
    Ok(())
}

// A real compiler, filesystem and process restart. The model is deterministic.
// Keep the independent acceptance cases out of the working directory.
#[tokio::test]
#[cfg(unix)]
async fn phonebook_goal_restarts_fixes_delete_and_persists() -> Result<()> {
    let root = tempfile::tempdir()?;
    let work = root.path().join("phonebook");
    std::fs::create_dir(&work)?;
    let open =
        |resume| store::Session::open(root.path().join("history"), work.to_str().unwrap(), resume);
    let mut session = open(false)?;
    let code = r#"cat > main.rs <<'RS'
use std::{env,fs,collections::BTreeMap};
fn main(){
 let args: Vec<_> = env::args().collect();
 let mut entries:BTreeMap<String,String>=fs::read_to_string("book").unwrap_or_default()
   .lines().filter_map(|l|l.split_once('\t')).map(|(k,v)|(k.into(),v.into())).collect();
 match args[1].as_str(){
 "add"=>{ entries.insert(args[2].clone(),args[3].clone()); },
 "get"=>{println!("{}",entries.get(&args[2]).map(String::as_str).unwrap_or("NOT_FOUND"));return;},
 "remove"=>{entries.remove("wrong");},
 _=>panic!()
 }
 fs::write("book",entries.into_iter().map(|(k,v)|format!("{k}\t{v}\n")).collect::<String>()).unwrap();
}
RS
cat > Makefile <<'MK'
.PHONY: phone test
phone: main.rs
	rustc main.rs -o phone
test: phone
	./phone add Alice 100
	./phone remove Alice
	test "$$(./phone get Alice)" = NOT_FOUND
MK
echo 1 >> writes"#;
    let (api, worker) = scripted_model(vec![
        step("seed", "edit", code),
        step("fail", "verify", "make test"),
        reply("Done"),
        reply("DONE"),
        reply("Paused for the user"),
        reply("BLOCKED"),
    ])?;
    api.turn(
        &mut session,
        "/goal Write a Rust phonebook with add get remove and persistent storage",
        &vec![],
    )
    .await?;
    worker.join().unwrap()?;
    drop(session);
    let mut s = open(true)?;
    let (api, worker) = scripted_model(vec![
        step("seed", "edit", code),
        step(
            "fix",
            "edit",
            r#"test ! -e main.rs.bak && sed -i.bak 's/remove("wrong")/remove(\&args[2])/' main.rs"#,
        ),
        step("verify", "verify", "make test"),
        reply("Fixed delete"),
        reply("DONE"),
    ])?;
    if let Err(err) = api.turn(&mut s, "/goal resume", &vec![]).await {
        for msg in &s.items {
            if msg["type"] == "function_call_output" {
                eprintln!("{}", msg["output"]);
            }
        }
        return Err(err);
    }
    worker.join().unwrap()?;
    assert_eq!(std::fs::read_to_string(work.join("writes"))?, "1\n");
    assert!(std::fs::read_to_string(work.join("main.rs.bak"))?.contains("wrong"));
    let run = |args: &[&str]| -> Result<String> {
        let r = std::process::Command::new(work.join("phone"))
            .args(args)
            .current_dir(&work)
            .output()?;
        ensure!(r.status.success(), "phonebook failed");
        Ok(String::from_utf8(r.stdout)?.trim().to_owned())
    };
    run(&["add", "김 민", "010"])?;
    run(&["add", "Lee", "123"])?;
    assert_eq!(run(&["get", "김 민"])?, "010");
    run(&["remove", "김 민"])?;
    assert_eq!(run(&["get", "김 민"])?, "NOT_FOUND");
    assert_eq!(run(&["get", "Lee"])?, "123");
    Ok(())
}

#[tokio::test]
async fn isolated_writers_propose_and_apply_nonconflicting_changes() -> Result<()> {
    let d = tempfile::tempdir()?;
    let work = d.path().join("repo");
    std::fs::create_dir(&work)?;
    ensure!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&work)
            .status()?
            .success(),
        "git"
    );
    std::fs::write(work.join("base"), "known")?;
    std::fs::write(work.join(".env"), "dummy")?;
    let mut s = store::Session::open(d.path().join("db"), work.to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        step(
            "write",
            "edit",
            "test ! -f .env && test -e base && echo x > left",
        ),
        step(
            "write",
            "edit",
            "test ! -f .env && test -e base && echo y > right",
        ),
        step("test", "verify", "test -f left || test -f right"),
        step("test", "verify", "test -f left || test -f right"),
        reply("Ready"),
        reply("Ready"),
        reply("DONE"),
        reply("DONE"),
    ])?;
    api.turn(&mut s, "/parallel create left || create right", &vec![])
        .await?;
    mock.join().unwrap()?;
    assert!(!work.join("left").exists() && !work.join("right").exists());
    let proposals = checkpoint::local(&s, "/proposals").unwrap()?;
    assert_eq!(proposals.lines().count(), 3);
    for id in proposals.lines().skip(1) {
        assert!(
            checkpoint::local(&s, &format!("/proposal {id}"))
                .unwrap()?
                .contains("new file")
        );
        checkpoint::local(&s, &format!("/apply {id}")).unwrap()?;
        assert!(
            checkpoint::local(&s, &format!("/apply {id}"))
                .unwrap()
                .is_err()
        );
    }
    assert!(work.join("left").exists() && work.join("right").exists());
    assert_eq!(
        usage::dashboard(&s.library.db, s.id, work.to_str().unwrap())?["calls"],
        8
    );
    Ok(())
}

#[tokio::test]
async fn steering_survives_restart_and_invalidates_stale_calls() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let cwd = tmp.path().to_str().unwrap();
    let mut session = store::Session::open(tmp.path().into(), cwd, false)?;
    let (log, _) = journal::Journal::open(&session, false)?;
    session
        .items
        .push(json!({"role":"user","content":"Fix movement"}));
    session.save(0)?;
    let run = activity::Activity::new(false);
    *run.inbox.lock().unwrap() = Some(log.inbox()?);
    run.clone()
        .scope(journal::CURRENT.scope(log, async {
            assert!(!journal::stale(0, false)?);
            run.inbox
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .send("Keep keyboard controls")?;
            assert!(journal::stale(0, true)?);
            assert!(run.inbox.lock().unwrap().is_some());
            Ok(())
        }))
        .await?;
    let (resumed, _) = journal::Journal::open(&session, true)?;
    run.clone()
        .scope(journal::CURRENT.scope(resumed, async {
            assert_eq!(journal::updates()?, vec!["Keep keyboard controls"]);
            assert!(!journal::stale(1, true)?);
            assert!(run.inbox.lock().unwrap().is_none());
            Ok(())
        }))
        .await?;
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn cargo_workspace_fixture_is_self_contained() -> Result<()> {
    let dir = tempfile::Builder::new()
        .prefix(".supercode-test-")
        .tempdir_in(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap(),
        )?;
    let scratch = tempfile::tempdir()?;
    let (status, text) = harness::agent_execute(
        "cargo init --name example --vcs none . && cargo test --offline",
        dir.path().to_str().unwrap(),
        &scratch,
        Some(Duration::from_secs(30)),
    )?;
    assert!(status.success(), "{text}");
    Ok(())
}

#[tokio::test]
async fn interrupted_advisor_is_never_charged_twice() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let (log, _) = journal::Journal::open(&session, false)?;
    session.items.push(json!({"role":"user","content":"test"}));
    session.save(0)?;
    journal::CURRENT
        .scope(log, async {
            assert!(journal::claim_advisor(json!({})).unwrap());
            assert!(!journal::claim_advisor(json!({})).unwrap());
        })
        .await;
    let (log, recovery) = journal::Journal::open(&session, true)?;
    assert!(recovery.is_some());
    journal::CURRENT
        .scope(log, async {
            assert!(!journal::claim_advisor(json!({})).unwrap());
        })
        .await;
    Ok(())
}

#[tokio::test]
async fn declined_web_command_never_reaches_bash() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut session = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let command = "echo changed > marker";
    let (api, mock) = scripted_model(vec![step("write", "edit", command)])?;
    let run = activity::Activity::web(true);
    let images = vec![];
    let task = run
        .clone()
        .scope(api.turn(&mut session, "Write the marker file", &images));
    let deny = async {
        loop {
            if let Some(prompt) = run.approval() {
                assert_eq!(prompt["command"], command);
                run.decide(prompt["id"].as_str().unwrap(), false).unwrap();
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let (result, ()) =
        tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(task, deny) }).await?;
    assert!(result.unwrap_err().to_string().contains("declined"));
    assert!(!dir.path().join("marker").exists());
    assert_eq!(mock.join().unwrap()?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn cancel_one_writer_preserves_sibling_proposal() -> Result<()> {
    let d = tempfile::tempdir()?;
    let work = d.path().join("repo");
    std::fs::create_dir(&work)?;
    ensure!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&work)
            .status()?
            .success(),
        "git"
    );
    let mut session = store::Session::open(d.path().join("db"), work.to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        step("write", "edit", "echo yes > result"),
        step("write", "edit", "echo yes > result"),
        step("verify", "verify", "test -s result"),
        reply("Ready"),
        reply("DONE"),
    ])?;
    let run = activity::Activity::web(true);
    let images = vec![];
    let task = run.clone().scope(api.turn(
        &mut session,
        "/parallel write first || write second",
        &images,
    ));
    let control = async {
        let mut cancelled = None;
        let mut count = 0;
        while count < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            let Some(p) = run.approval() else { continue };
            let n = p["worker"].as_u64().unwrap();
            if cancelled.is_none() {
                let jobs = run.workers();
                let id = jobs.iter().find(|w| w["number"] == n).unwrap()["id"]
                    .as_str()
                    .unwrap();
                assert!(activity::Activity::web(true).cancel_worker(id).is_err());
                run.cancel_worker(id).unwrap();
                cancelled = Some(n);
            } else if cancelled != Some(n) {
                run.decide(p["id"].as_str().unwrap(), true).unwrap();
                count += 1;
            }
        }
    };
    let (out, ()) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::join!(task, control)
    })
    .await?;
    let out = out?;
    assert!(out.contains("Worker cancelled") && out.contains("/proposal "));
    assert!(run.workers().is_empty() && !run.stop.is_cancelled());
    assert_eq!(mock.join().unwrap()?.len(), 5);
    assert!(!work.join("result").exists());
    assert_eq!(
        checkpoint::local(&session, "/proposals")
            .unwrap()?
            .lines()
            .count(),
        2
    );
    let status = journal::progress(&session)?;
    assert_eq!(status, checkpoint::local(&session, "/tasks 1").unwrap()?);
    assert!(status.contains("Saved") && status.contains("Stopped"));
    assert!(status.contains("1 steps passed · 1 failed"), "{status}");
    drop(session);
    let mut restored = store::Session::open(d.path().join("db"), work.to_str().unwrap(), true)?;
    let (retry, worker) = scripted_model(vec![
        step("retry", "edit", "echo recovered > recovered"),
        step("checked", "verify", "test -s recovered"),
        reply("Ready"),
        reply("DONE"),
    ])?;
    assert!(journal::Journal::pending_parallel(&restored)?);
    let answer = retry.turn(&mut restored, "continue", &vec![]).await?;
    assert!(!journal::Journal::pending_parallel(&restored)?);
    assert_eq!(answer.matches("already completed").count(), 1);
    assert_eq!(worker.join().unwrap()?.len(), 4);
    assert_eq!(
        checkpoint::local(&restored, "/proposals")
            .unwrap()?
            .lines()
            .count(),
        3
    );
    assert_eq!(
        usage::dashboard(&restored.library.db, restored.id, work.to_str().unwrap())?["calls"],
        9
    );
    assert!(journal::progress(&restored)?.contains("2 steps passed · 0 failed"));
    assert!(
        retry
            .turn(&mut restored, "/parallel resume", &vec![])
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn verify_behavior_after_repair_even_if_reviewer_accepts_early() -> Result<()> {
    let root = tempfile::tempdir()?;
    let work = root.path().join("project");
    std::fs::create_dir(&work)?;
    std::fs::write(work.join("double.sh"), "echo $(( $1 + $1 + 1 ))\n")?;
    let mut session = store::Session::open(root.path().join("db"), work.to_str().unwrap(), false)?;
    let checks = r#"set -e
test "$(bash double.sh 3)" = 6
test "$(bash double.sh 0)" = 0
echo PASS"#;
    let write = format!("cat > check.sh <<'CHECK'\n{checks}\nCHECK");
    let (api, mock) = scripted_model(vec![
        step("regression", "edit", &write),
        step("reproduce", "verify", "bash check.sh"),
        reply("Done before repair"),
        reply("DONE"),
        step("repair", "edit", "echo 'echo $(( $1 * 2 ))' > double.sh"),
        reply("Done before retest"),
        reply("DONE"),
        step("rerun", "verify", "bash check.sh"),
        reply("Fixed and tested"),
        reply("DONE"),
    ])?;
    let answer = api
        .turn(
            &mut session,
            "Fix double.sh and test doubling, including zero",
            &vec![],
        )
        .await?;
    let calls = mock.join().unwrap()?;
    assert_eq!(answer, "Fixed and tested");
    assert_eq!(calls.len(), 10);
    let prompt = calls[0]["instructions"].as_str().unwrap();
    for rule in [
        "write or extend automated tests",
        "through Bash",
        "project-local Playwright",
        "rerun the failing test",
        "Explicit user instructions always take precedence",
    ] {
        assert!(prompt.contains(rule), "Missing instruction: {rule}");
    }
    assert!(
        calls[3]["instructions"]
            .as_str()
            .unwrap()
            .contains("unrelated success")
    );
    assert_eq!(
        std::fs::read_to_string(work.join("check.sh"))?,
        format!("{checks}\n")
    );
    let mut q=session.library.db.prepare("SELECT json_extract(detail,'$.status') FROM agent_progress WHERE kind='result' AND json_extract(detail,'$.phase')='verify' ORDER BY id")?;
    let codes = q
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(codes, vec![1, 0]);
    Ok(())
}

#[tokio::test]
async fn explicit_no_test_instruction_stops_after_the_requested_edit() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut session =
        store::Session::open(root.path().join("db"), root.path().to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        step("edit", "edit", "echo updated > note.txt"),
        reply("Updated note.txt. Tests skipped as requested."),
        reply("LIMITED"),
    ])?;
    let answer = api
        .turn(
            &mut session,
            "Write updated to note.txt. Do not run tests.",
            &vec![],
        )
        .await?;
    assert!(answer.contains("skipped"));
    assert_eq!(mock.join().unwrap()?.len(), 3);
    assert_eq!(
        std::fs::read_to_string(root.path().join("note.txt"))?,
        "updated\n"
    );
    Ok(())
}

#[tokio::test]
async fn blocked_bash_preserves_untracked_files_and_agent_can_continue() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let work = dir.path().join("project");
    std::fs::create_dir(&work)?;
    let cwd = work.to_str().unwrap();
    let original = work.join("notes.txt");
    std::fs::write(&original, "keep me")?;
    let dangerous = "echo overwritten > notes.txt && rm notes.txt";
    let scratch = tempfile::tempdir()?;
    assert!(harness::bash(dangerous, cwd).is_err());
    assert!(harness::agent_execute(dangerous, cwd, &scratch, None).is_err());
    let mut terminals = pty::Terminals::default();
    assert!(
        terminals
            .handle(1, cwd, &format!("/pty start {dangerous}"))
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&original)?, "keep me");
    let mut session = store::Session::open(dir.path().join("db"), cwd, false)?;
    let (api, mock) = scripted_model(vec![
        step("unsafe", "edit", dangerous),
        step("safe", "edit", "echo new > new.txt"),
        step("check", "verify", "test -s new.txt && test -s notes.txt"),
        reply("Created new.txt"),
        reply("DONE"),
    ])?;
    let result = api
        .turn(
            &mut session,
            "Create new.txt and keep existing notes",
            &vec![],
        )
        .await?;
    let calls = mock.join().unwrap()?;
    assert_eq!(result, "Created new.txt");
    assert!(
        calls[0]["instructions"]
            .as_str()
            .unwrap()
            .contains("Never delete user data")
    );
    assert!(
        calls[1]["input"]
            .to_string()
            .contains("Blocked before execution")
    );
    assert_eq!(std::fs::read_to_string(&original)?, "keep me");
    assert_eq!(std::fs::read_to_string(work.join("new.txt"))?, "new\n");
    let events: i64 = session.library.db.query_row(
        "SELECT COUNT(*) FROM agent_progress WHERE kind='safety_blocked'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(events, 1);
    Ok(())
}

#[test]
fn agent_quality_rejects_false_success_after_failure() -> Result<()> {
    for cmd in [
        "true",
        ":",
        "pwd",
        "ls",
        "git status --short",
        "cargo build",
        "make test || true",
        "false; echo PASS",
    ] {
        let mut t = task::Task::new("fix the unit test", &[]);
        t.command("make test")?;
        t.result("a", "verify", false, "assertion failed", false);
        t.command(cmd)?;
        t.result("b", "verify", true, "PASS", false);
        assert!(!t.has_verification(), "{cmd} hid a failing test");
        t.command("python3 -m unittest")?;
        t.result("c", "verify", true, "OK", false);
        assert!(t.has_verification());
    }
    Ok(())
}

#[test]
fn agent_quality_recovers_only_matching_checklists() {
    let call = |id: &str| json!({"type":"function_call","call_id":id,"arguments":json!({"remaining":[id]}).to_string()});
    let mut rows = vec![
        json!({"role":"user","content":"fix calc"}),
        call("first"),
        call("second"),
        json!({"type":"function_call_output","call_id":"first","output":"exit status: 0\n"}),
        json!({"type":"function_call_output","call_id":"second","output":"exit status: 1\n"}),
    ];
    let feedback = |rows: &[Value]| {
        let mut t = task::Task::new("continue", rows);
        let mut input = vec![];
        t.feedback(&mut input);
        input
    };
    let hints = feedback(&rows);
    assert!(hints[0]["content"].as_str().unwrap().contains("first"));
    rows.push(json!({"role":"user","content":"create another project"}));
    assert!(feedback(&rows).is_empty());
}

#[test]
fn resume_named_parallel_task_is_scoped_and_skips_saved_work() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().into(), "project", false)?;
    for name in ["original", "later"] {
        let start = s.items.len();
        let (log, _) = journal::Journal::open(&s, false)?;
        s.items
            .push(json!({"role":"user","content":format!("/parallel {name} || sibling")}));
        s.save(start)?;
        log.append("begin", json!({"workers":2}))?;
        log.finish_worker(1, false, name, None, None)?;
        log.finish("paused")?;
    }
    drop(s);
    let s = store::Session::open(dir.path().into(), "project", true)?;
    let (log, tasks) = journal::Journal::parallel_resume(&s, Some(inspect::task_index("#1")?))?;
    assert_eq!(tasks, "original || sibling");
    assert_eq!(log.saved_worker(1)?.as_deref(), Some("original"));
    assert_eq!(log.saved_worker(2)?, None);
    log.finish("done")?;
    assert!(journal::Journal::parallel_resume(&s, Some(0)).is_err());
    assert!(journal::Journal::parallel_resume(&s, Some(42)).is_err());
    assert!(inspect::task_index("0").is_err());
    let sibling = store::Session::open(dir.path().into(), "project", false)?;
    assert!(journal::Journal::parallel_resume(&sibling, Some(0)).is_err());
    Ok(())
}

#[tokio::test]
async fn premature_done_cannot_hide_a_failing_behavior_check() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().join("db"), dir.path().to_str().unwrap(), false)?;
    let path = dir.path().join("calc.sh");
    std::fs::write(&path, "echo $(( $1 - $2 ))\n")?;
    let check = r#"test "$(bash calc.sh 3 2)" = 5"#;
    let (api, mock) = scripted_model(vec![
        step("reproduce", "verify", check),
        step("noncheck", "verify", "true"),
        reply("Already fixed"),
        reply("DONE"),
        step("repair", "edit", "echo 'echo $(( $1 + $2 ))' > calc.sh"),
        step("rerun", "verify", check),
        reply("Repaired and verified"),
        reply("DONE"),
    ])?;
    let answer = api.turn(&mut s, "Fix addition in calc.sh", &vec![]).await?;
    assert_eq!(answer, "Repaired and verified");
    let calls = mock.join().unwrap()?;
    assert!(calls[4]["input"].to_string().contains("rerun"));
    assert!(
        harness::bash(
            r#"test "$(bash calc.sh -13 4)" = -9"#,
            dir.path().to_str().unwrap()
        )?
        .0
        .success()
    );
    Ok(())
}

#[tokio::test]
async fn declined_local_work_is_not_recorded_as_completed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![
        json!({"type":"message","role":"assistant","content":[{"type":"refusal","refusal":"Unable to complete this request."}]}),
    ])?;
    let answer = api
        .turn(&mut s, "Implement the requested changes", &vec![])
        .await?;
    assert!(answer.starts_with("Unable"));
    assert!(journal::progress(&s)?.contains("Blocked"));
    assert_eq!(mock.join().unwrap()?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn interactive_question_is_routed_without_bash_and_saved() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    let ask = json!({"type":"function_call","call_id":"pick","name":"ask_user","arguments":json!({"question":"Output format?","choices":["CSV","JSON"]}).to_string()});
    let (api, mock) = scripted_model(vec![
        ask,
        step("write", "edit", "echo JSON > result"),
        step("check", "verify", "test $(cat result) = JSON"),
        reply("Done"),
        reply("DONE"),
    ])?;
    let run = activity::Activity::web(false);
    let handle = async {
        let q = run.questions.as_ref().unwrap();
        loop {
            if let Some(v) = q.current() {
                assert_eq!(v["question"], "Output format?");
                assert!(run.decide(v["id"].as_str().unwrap(), true).is_err());
                q.answer(&json!({"question":v["id"],"choice":1})).unwrap();
                break;
            }
            tokio::task::yield_now().await;
        }
    };
    let images = vec![];
    let (answer, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(
            run.clone()
                .scope(api.turn(&mut s, "write the selected format", &images)),
            handle
        )
    })
    .await?;
    assert_eq!(answer?, "Done");
    let requests = mock.join().unwrap()?;
    assert_eq!(requests[0]["tools"][1]["name"], "ask_user");
    assert_eq!(requests[1]["input"][2]["call_id"], "pick");
    assert!(
        requests[1]["input"][2]["output"]
            .as_str()
            .unwrap()
            .contains("JSON")
    );
    drop(s);
    let saved = store::Session::open(dir.path().into(), cwd, true)?;
    assert_eq!(saved.items[1]["name"], "ask_user");
    assert_eq!(
        saved.library.db.query_row(
            "SELECT count(*) FROM agent_progress WHERE kind='started'",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    Ok(())
}

#[tokio::test]
async fn interrupted_writer_draft_survives_scratch_removal_and_rejects_conflicts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("project");
    std::fs::create_dir(&work)?;
    ensure!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&work)
            .status()?
            .success(),
        "git"
    );
    let cwd = work.to_str().unwrap();
    let db = tmp.path().join("state");
    let s = store::Session::open(db.clone(), cwd, false)?;
    let sid = s.id;
    let repo = checkpoint::Repo::open(&s)?.unwrap();
    let base = repo.capture()?;
    let worker = repo.worker(&base)?;
    let scratch = std::path::PathBuf::from(&worker.session.library.cwd);
    let draft = worker.draft(&base, 1)?;
    let log = journal::Journal::open(&s, false)?.0;
    journal::PARENT
        .scope(log, async {
            std::fs::write(scratch.join(".env"), "excluded")?;
            std::fs::write(scratch.join("a.txt"), "first")?;
            draft.save()?;
            std::fs::write(scratch.join("a.txt"), "latest")?;
            std::fs::write(scratch.join("b.txt"), "other")?;
            draft.save()
        })
        .await?;
    drop(worker);
    drop(s);
    assert!(!scratch.exists());
    let restored = store::Session::by_id(db.clone(), cwd, sid)?;
    let sibling = store::Session::open(db, cwd, false)?;
    let id = draft.id;
    let show = format!("/draft {id}");
    assert!(
        !checkpoint::local(&sibling, &show)
            .unwrap()?
            .contains("latest")
    );
    let list = checkpoint::local(&restored, "/drafts").unwrap()?;
    assert_eq!(list.lines().count(), 2);
    assert!(list.contains(&id));
    let diff = checkpoint::local(&restored, &show).unwrap()?;
    assert!(diff.contains("latest") && !diff.contains("excluded"));
    std::fs::write(work.join("a.txt"), "local")?;
    let recover = format!("/recover {id}");
    let error = checkpoint::local(&restored, &recover).unwrap().unwrap_err();
    assert!(error.to_string().contains("a.txt"));
    assert!(!work.join("b.txt").exists());
    checkpoint::local(&restored, &format!("{recover} b.txt")).unwrap()?;
    assert_eq!(std::fs::read_to_string(work.join("a.txt"))?, "local");
    assert_eq!(std::fs::read_to_string(work.join("b.txt"))?, "other");
    checkpoint::local(&restored, "/undo").unwrap()?;
    assert!(!work.join("b.txt").exists());
    Ok(())
}

#[tokio::test]
async fn restart_only_one_of_two_unfinished_workers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("project");
    std::fs::create_dir(&work)?;
    ensure!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&work)
            .status()?
            .success(),
        "git"
    );
    let mut s = store::Session::open(tmp.path().join("db"), work.to_str().unwrap(), false)?;
    let log = journal::Journal::open(&s, false)?.0;
    s.items
        .push(json!({"role":"user","content":"/parallel write first || write second"}));
    s.save(0)?;
    log.append("begin", json!({"workers":2}))?;
    log.finish("paused")?;
    let (api, mock) = scripted_model(vec![
        step("edit", "edit", "echo example > result"),
        step("check", "verify", "test -s result"),
        reply("Ready"),
        reply("DONE"),
    ])?;
    assert!(
        api.turn(&mut s, "/parallel resume 1 3", &vec![])
            .await
            .is_err()
    );
    let answer = api.turn(&mut s, "/parallel resume 1 2", &vec![]).await?;
    assert!(answer.contains("Worker 1 (left paused)"), "{answer}");
    assert!(journal::Journal::pending_parallel(&s)?);
    assert_eq!(mock.join().unwrap()?.len(), 4);
    let status = checkpoint::local(&s, "/tasks 1 2").unwrap()?;
    assert!(
        status.contains("verify • exit 0") && status.contains("Saved"),
        "{status}"
    );
    assert!(checkpoint::local(&s, "/tasks 1 1").unwrap().is_err());
    assert!(
        checkpoint::local(&s, "/drafts")
            .unwrap()?
            .contains("No unfinished")
    );
    assert!(!work.join("result").exists());
    Ok(())
}

#[tokio::test]
async fn interactive_decision_is_persisted_and_does_not_approve_bash() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("project");
    std::fs::create_dir(&work)?;
    let db = tmp.path().join("state");
    let mut session = store::Session::open(db.clone(), work.to_str().unwrap(), false)?;
    let question = json!({"type":"function_call","name":"ask_user","call_id":"choice1","arguments":json!({"question":"What format?","choices":["Text","CSV"]}).to_string()});
    let (api, mock) = scripted_model(vec![
        question,
        step("write", "edit", "printf 'a,b' > result.csv"),
        step("check", "verify", "test -s result.csv"),
        reply("Ready"),
        reply("DONE"),
    ])?;
    let run = activity::Activity::web(true);
    let control = async {
        let queue = run.questions.as_ref().unwrap();
        loop {
            if let Some(p) = queue.current() {
                assert!(!work.join("result.csv").exists());
                assert!(run.decide(p["id"].as_str().unwrap(), true).is_err());
                queue
                    .answer(&json!({"question":p["id"],"choice":1}))
                    .unwrap();
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        for n in 0..2 {
            loop {
                if let Some(p) = run.approval() {
                    if n == 0 {
                        assert!(!work.join("result.csv").exists());
                    }
                    run.decide(p["id"].as_str().unwrap(), true).unwrap();
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    };
    let images = vec![];
    let task = run
        .clone()
        .scope(api.turn(&mut session, "Write a report and verify it", &images));
    let (result, ()) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(task, control)
    })
    .await?;
    result?;
    let requests = mock.join().unwrap()?;
    assert_eq!(requests[0]["tools"][1]["name"], "ask_user");
    let selection = requests[1]["input"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["type"] == "function_call_output" && r["call_id"] == "choice1")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(selection["output"].as_str().unwrap())?,
        json!({"permission_granted":false,"selected":"CSV"})
    );
    drop(session);
    let restored = store::Session::open(db, work.to_str().unwrap(), true)?;
    assert_eq!(
        restored.library.db.query_row(
            "SELECT count(*) FROM agent_progress WHERE kind IN ('question','choice')",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    Ok(())
}

#[tokio::test]
async fn new_cargo_cli_gets_a_launcher_check_before_completion() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("project");
    std::fs::create_dir(&work)?;
    let mut session = store::Session::open(tmp.path().join("db"), work.to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(new_cli_steps())?;
    api.turn(&mut session, "Create a Rust CLI", &vec![]).await?;
    let requests = mock.join().unwrap()?;
    assert!(
        requests[3]["input"]
            .to_string()
            .contains("lacks a root Makefile")
    );
    assert!(work.join("Makefile").exists());
    std::fs::rename(work.join("Makefile"), work.join("saved"))?;
    assert!(project::missing_launcher(&work, "Create a Rust CLI"));
    assert!(!project::missing_launcher(
        &work,
        "Create a Rust CLI using only Cargo"
    ));
    assert!(!project::missing_launcher(
        &work,
        "Create a Rust CLI without Makefile"
    ));
    Ok(())
}

pub(crate) fn plan_build_steps() -> Vec<Value> {
    vec![
        reply("Read marker.txt, then write a status file and check it."),
        step("write_status", "edit", "printf ready > status.txt"),
        step(
            "verify_status",
            "verify",
            "test \"$(cat status.txt)\" = ready",
        ),
        reply("Written and checked"),
        reply("DONE"),
    ]
}

pub(crate) fn assert_plan_build(requests: &[Value]) {
    assert_eq!(requests.len(), 5);
    assert!(requests[0].get("tools").is_none());
    assert!(requests[0]["input"].to_string().contains("marker.txt"));
    assert_eq!(requests[1]["tools"][0]["name"], "bash");
    assert!(
        requests[1]["input"]
            .to_string()
            .contains("Original request: Write a status file")
    );
}

#[tokio::test]
async fn local_plan_and_explicit_build_are_scoped_to_session_and_folder() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("work");
    std::fs::create_dir(&work)?;
    std::fs::write(work.join("marker.txt"), "before")?;
    let history = tmp.path().join("history");
    let cwd = work.to_str().unwrap();
    let mut s = store::Session::open(history.clone(), cwd, false)?;
    let (api, mock) = scripted_model(plan_build_steps())?;
    assert!(api.turn(&mut s, "/build", &vec![]).await.is_err());
    api.turn(&mut s, "/plan Write a status file", &vec![])
        .await?;
    assert!(!work.join("status.txt").exists());
    s.library.cwd = "other".into();
    assert!(project::build_request(&s, "/build").is_err());
    drop(s);
    let mut s = store::Session::open(history, cwd, true)?;
    api.turn(&mut s, "/build", &vec![]).await?;
    assert_eq!(std::fs::read_to_string(work.join("status.txt"))?, "ready");
    assert!(project::build_request(&s, "/build").is_err());
    assert_plan_build(&mock.join().unwrap()?);
    Ok(())
}

pub(crate) fn new_cli_steps() -> Vec<Value> {
    vec![
        step(
            "write",
            "edit",
            "mkdir src && printf 'fn main() {}' > src/main.rs && printf '[package]\\nname=\"demo\"\\nversion=\"0.1.0\"\\n' > Cargo.toml",
        ),
        step("verify", "verify", "test -s src/main.rs"),
        reply("Ready"),
        step(
            "makefile",
            "edit",
            "printf 'run start end test:\\n\\t@true\\n' > Makefile",
        ),
        step("check", "verify", "make -n run start end test"),
        reply("Created a CLI and its Makefile"),
        reply("DONE"),
    ]
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn plain_make_run_returns_with_live_http_server() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("work");
    std::fs::create_dir(&root)?;
    let cwd = root.to_str().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port();
    std::fs::write(
        root.join("Makefile"),
        format!("run:\n\t@exec python3 -m http.server {port} --bind 127.0.0.1\n"),
    )?;
    let mut s = store::Session::open(dir.path().join("history"), cwd, false)?;
    let mut launch = step("launch", "verify", "make run");
    let mut args: Value = serde_json::from_str(launch["arguments"].as_str().unwrap())?;
    args["timeout_seconds"] = json!(4);
    launch["arguments"] = json!(args.to_string());
    let (api, worker) = scripted_model(vec![launch])?;
    let answer = api.turn(&mut s, "run", &vec![]).await?;
    assert!(answer.contains(&format!("127.0.0.1:{port}")), "{answer}");
    assert_eq!(worker.join().unwrap()?.len(), 1);
    assert!(
        reqwest::get(format!("http://127.0.0.1:{port}/"))
            .await?
            .status()
            .is_success()
    );
    s.server.handle(cwd, "/server stop").await?;
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
    Ok(())
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn custom_server_tool_background_port() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let mut s = store::Session::open(dir.path().join("history"), cwd, false)?;
    let mut launch = step(
        "custom",
        "verify",
        &format!("exec python3 -m http.server {port} --bind 127.0.0.1"),
    );
    let mut args: Value = serde_json::from_str(launch["arguments"].as_str().unwrap())?;
    args["background_port"] = json!(port);
    launch["arguments"] = json!(args.to_string());
    let (api, worker) = scripted_model(vec![launch])?;
    let answer = api.turn(&mut s, "서버 실행해줘", &vec![]).await?;
    assert!(answer.contains("Listening"), "{answer}");
    let requests = worker.join().unwrap()?;
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]["tools"][0]
            .to_string()
            .contains("background_port")
    );
    assert_eq!(s.server.snapshot(cwd)?.unwrap()["port"], port);
    s.server.handle(cwd, "/server stop").await?;
    assert!(s.server.snapshot(cwd)?.is_none());
    Ok(())
}

#[tokio::test]
async fn glimmer_run_skips_test_and_finishes_on_program_output() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().unwrap();
    std::fs::write(
        dir.path().join("Makefile"),
        "test:\n\t@touch unwanted\nrun:\n\t@echo demo-ok\n",
    )?;
    let mut s = store::Session::open(dir.path().into(), cwd, false)?;
    let (mut api, mock) = scripted_model(vec![
        step("t", "verify", "make test"),
        step("r", "verify", "make run"),
    ])?;
    api.model = "muse-glimmer-1.5:30b".into();
    api.turn(&mut s, "run", &vec![]).await?;
    assert_eq!(mock.join().unwrap()?.len(), 2);
    assert!(!dir.path().join("unwanted").exists());
    assert!(
        s.items
            .iter()
            .any(|v| v["output"].as_str().is_some_and(|o| o.contains("demo-ok")))
    );
    Ok(())
}

#[tokio::test]
async fn glimmer_batch_stops_on_failure_and_preserves_call_pairs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = store::Session::open(dir.path().into(), dir.path().to_str().unwrap(), false)?;
    let (mut api, mock) = scripted_model(vec![
        json!({"mock_calls":[step("one","edit","printf first > marker"),step("two","verify","false"),step("three","edit","printf wrong > marker")]}),
        step("fixed", "verify", "test $(cat marker) = first"),
        reply("Verified"),
        reply("DONE"),
    ])?;
    api.model = "muse-glimmer-1.5:30b".into();
    api.turn(&mut s, "write first in marker and check", &vec![])
        .await?;
    let requests = mock.join().unwrap()?;
    assert_eq!(requests[0]["parallel_tool_calls"], true);
    let results: Vec<_> = requests[1]["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["type"] == "function_call_output")
        .collect();
    assert_eq!(results.len(), 3);
    assert_eq!(results[2]["call_id"], "three");
    assert!(results[2]["output"].as_str().unwrap().contains("Skipped"));
    assert_eq!(std::fs::read_to_string(dir.path().join("marker"))?, "first");
    Ok(())
}

#[test]
fn matching_diagnostics_require_new_strategy_without_cloud_on_first_failure() -> Result<()> {
    let mut t = task::Task::new("fix compiler error", &[]);
    for i in 0..2 {
        t.command(&format!("make test CASE={i}"))?;
        t.result(
            "call",
            "verify",
            false,
            "error[E0308]: mismatched types",
            false,
        );
        assert_eq!(t.advice_reason().is_some(), i == 1);
    }
    let mut notes = vec![];
    t.feedback(&mut notes);
    assert!(
        notes[0]["content"]
            .as_str()
            .unwrap()
            .contains("Change approach")
    );
    Ok(())
}

#[tokio::test]
async fn run_only_returns_failure_without_retrying_or_repairing() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("work");
    std::fs::create_dir(&work)?;
    std::fs::write(work.join("demo.sh"), "echo failed; exit 7")?;
    let mut session = store::Session::open(tmp.path().join("db"), work.to_str().unwrap(), false)?;
    let (api, mock) = scripted_model(vec![step("run", "verify", "bash demo.sh")])?;
    let answer = api.turn(&mut session, "run", &vec![]).await?;
    assert!(answer.contains("status 7"), "{answer}");
    assert_eq!(mock.join().unwrap()?.len(), 1);
    Ok(())
}

#[test]
fn context_rewind_preserves_prefix_and_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let mut s = store::Session::open(dir.into(), "workspace", false)?;
    std::fs::write(dir.join("project.rs"), "kept")?;
    s.items = vec![
        json!({"role":"user","content":"first"}),
        json!({"type":"message","role":"assistant","content":[{"text":"answer"}]}),
        json!({"role":"user","content":[{"text":"second"},{"image_url":format!("data:image/png;base64,{PNG}")}]}),
        json!({"type":"function_call","name":"bash","call_id":"pair","arguments":"{}"}),
        json!({"type":"function_call_output","call_id":"pair","output":"output"}),
        json!({"type":"checkpoint","text":"obsolete"}),
        json!({"role":"user","content":"last"}),
    ];
    s.save(0)?;
    let revision = s.revision();
    let before = s.items.clone();
    assert!(s.revise(1, true).is_err());
    s.revise(4, false)?;
    assert_ne!(revision, s.revision());
    assert_eq!(s.items.len(), 4);
    assert_eq!(s.items[3], before[6]);
    assert_eq!(s.items[2], before[2]);
    s.revise(2, true)?;
    let reopened = store::Session::open(dir.into(), "workspace", true)?;
    assert_eq!(reopened.items, before[..2]);
    assert_eq!(std::fs::read_to_string(dir.join("project.rs"))?, "kept");
    assert_eq!(
        std::fs::read_to_string(dir.join(format!("{}.jsonl", s.id)))?
            .lines()
            .count(),
        2
    );
    assert_eq!(
        s.library.db.query_row(
            "SELECT count(*) FROM records WHERE session=?",
            [s.id],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    Ok(())
}

#[tokio::test]
async fn context_next_request_uses_only_retained_turns() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut session =
        store::Session::open(temp.path().into(), temp.path().to_str().unwrap(), false)?;
    session.items = vec![
        json!({"role":"user","content":"retained-question"}),
        reply("retained-answer"),
        json!({"role":"user","content":"discarded-question"}),
        reply("discarded-answer"),
    ];
    session.save(0)?;
    session.revise(2, true)?;
    let (api, mock) = scripted_model(vec![reply("Done")])?;
    api.turn(&mut session, "replacement-question", &vec![])
        .await?;
    let requests = mock.join().unwrap()?;
    let sent = requests[0]["input"].to_string();
    for text in [
        "retained-question",
        "retained-answer",
        "replacement-question",
    ] {
        assert!(sent.contains(text));
    }
    assert!(!sent.contains("discarded-"));
    Ok(())
}

#[tokio::test]
async fn quota_stream_error_is_actionable_and_not_retried() -> Result<()> {
    let (api, mock) = scripted_model(vec![json!({"mock_sse":[
        {"type":"response.created"},
        {"type":"response.in_progress"},
        {"type":"error","error":{"type":"insufficient_quota","code":"credit_balance_exhausted","message":"private detail"}}
    ]})])?;
    let err = api
        .complete(json!({"tools":[],"input":[]}))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("credit_balance_exhausted"), "{err}");
    assert!(!err.contains("private detail"));
    let requests = mock.join().unwrap()?;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["stream"], true);
    Ok(())
}

#[tokio::test]
async fn retry_stream_without_replaying_partial_tool_and_show_tool_free_summary() -> Result<()> {
    let (api, mock) = scripted_model(vec![
        json!({"mock_sse":[
            {"type":"response.function_call_arguments.delta","output_index":0,"delta":"partial"},
            {"type":"response.failed","response":{"status":"failed","error":{"code":"server_error"}}}
        ]}),
        json!({"mock_sse":[
            {"type":"response.output_text.delta","delta":"Rust "},
            {"type":"response.output_text.delta","delta":"quiz"},
            {"type":"response.completed","response":{"status":"completed","output":[reply("Rust quiz")],"usage":{"input_tokens":4,"output_tokens":2}}}
        ]}),
    ])?;
    let run = activity::Activity::web(false);
    let data = run
        .clone()
        .scope(api.request_model(json!({"input":[]}), false, true))
        .await?;
    assert_eq!(data["output"], json!([reply("Rust quiz")]));
    assert_eq!(run.live.borrow()["coding"]["text"], "Rust quiz");
    let requests = mock.join().unwrap()?;
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0], requests[1]);
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn run_uses_recent_standalone_source_over_unrelated_makefile() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().join("work");
    std::fs::create_dir(&work)?;
    std::fs::write(work.join("Makefile"), "run:\n\t@echo fibonacci-55\n")?;
    std::fs::write(
        work.join("binary_tree.rs"),
        r#"fn main() { println!("inverted-tree"); }"#,
    )?;
    let mut session = store::Session::open(tmp.path().join("db"), work.to_str().unwrap(), false)?;
    let cmd = r#"set -e
build_dir=$(mktemp -d ./binary_tree_build.XXXXXXXX)
rustc --edition=2021 binary_tree.rs -o "$build_dir/binary_tree"
"$build_dir/binary_tree"
rustc --test binary_tree.rs -o "$build_dir/tests"
"$build_dir/tests""#;
    session.items = vec![
        json!({"role":"user","content":"add print invert"}),
        json!({"type":"function_call","name":"bash","call_id":"build","arguments":json!({"phase":"verify","command":cmd}).to_string()}),
        json!({"type":"function_call_output","call_id":"build","output":"exit status: 0\nprevious tree"}),
        json!({"role":"assistant","content":"The binary tree example ran successfully."}),
        json!({"role":"user","content":"run"}),
        step("old", "verify", "make run"),
        json!({"type":"function_call_output","call_id":"old","output":"exit status: 0\nfibonacci-55"}),
        json!({"role":"assistant","content":"Program exited successfully."}),
    ];
    session.save(0)?;
    let (api, mock) = scripted_model(vec![])?;
    mock.join().unwrap()?;
    for request in ["run", "실행해줘"] {
        let start = session.items.len();
        let answer = api.turn(&mut session, request, &vec![]).await?;
        let output = session.items[start..]
            .iter()
            .find_map(|item| item["output"].as_str())
            .unwrap_or_default();
        assert!(output.contains("inverted-tree"), "{output} {answer}");
        assert!(work.join("binary_tree").is_file());
    }
    Ok(())
}
