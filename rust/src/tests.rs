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
    let mock = thread::spawn(move || -> Result<()> {
        for step in 0..2 {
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
                .unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body)?;
            let request: Value = serde_json::from_slice(&body)?;
            assert_eq!(request["tools"][0]["name"], "bash");
            assert!(request.get("include").is_none());
            assert_eq!(
                request["input"][0]["content"][1]["image_url"],
                format!("data:image/png;base64,{PNG}")
            );
            let item = if step == 0 {
                json!({"type":"function_call","name":"bash","call_id":"abc","arguments":json!({"command":"cp example.png \"$SUPERCODE_SCREENSHOT\"; printf hello >&2; exit 7"}).to_string()})
            } else {
                assert_eq!(
                    request["input"][3]["content"][1]["image_url"],
                    format!("data:image/png;base64,{PNG}")
                );
                let result = &request["input"][2];
                assert_eq!(result["call_id"], "abc");
                assert!(result["output"].as_str().unwrap().ends_with("7\nhello"));
                json!({"type":"message","content":[{"type":"output_text","text":"done"}]})
            };
            let response = json!({"status":"completed","output":[item]}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )?;
        }
        Ok(())
    });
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
    mock.join().unwrap()?;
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
    let input = harness::context(&items);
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
    assert!(rules.find("root policy").unwrap() < rules.find("local rule").unwrap());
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
    assert_eq!(harness::context(&history), history);
    history.push(json!({"type":"message","role":"assistant","content":[{"text":"summary"}]}));
    history.push(json!({"role":"user","content":"next"}));
    let sent = harness::context(&history);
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
