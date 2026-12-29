mod large {
    include!("benchmark.rs");
}

// Exercise the actual local agent and SSH worker with identical inputs.
const GOAL: &str = "Fix sum.sh so it adds its two signed integer arguments. The current script is echo $(( $1 - $2 )). Edit only sum.sh with a Bash call in phase edit. In a separate Bash call in phase verify run bash verify.sh and check for PASS. Stop once verified. No network, other files or installs.";
const BROKEN: &str = "echo $(( $1 - $2 ))\n";
const CHECK: &str = "set -eu\ntest \"$(bash sum.sh 7 2)\" = 9\necho PASS\n";
const EXTRA: &str = "bash sum.sh -7 4 && bash sum.sh 12 9 && bash sum.sh 0 -5";

#[tokio::test]
#[ignore = "Explicit Mac-only make testai. May incur API charges."]
async fn repair() -> Result<()> {
    use std::{env, fs};
    ensure!(
        env::var_os("CI").is_none()
            && env::var_os("GITHUB_ACTIONS").is_none()
            && env::var("SUPERCODE_ADVISOR").as_deref() == Ok("off")
            && env::var("SUPERCODE_AGENT_NETWORK").as_deref() == Ok("deny"),
        "Local test policy required"
    );
    let case = env::var("SUPERCODE_TESTAI")?;
    let (provider, ssh) = match case.as_str() {
        "glimmer-local" | "bench-local" => (Provider::Ollama, false),
        "glimmer-ssh" | "bench-ssh" => (Provider::Ollama, true),
        "openai-local" => (Provider::Openai, false),
        "openai-ssh" => (Provider::Openai, true),
        _ => bail!("Use make testai"),
    };
    println!("Stage: model and fixture");
    let api = selected_api(provider).await?;
    ensure!(
        api.model
            == if provider == Provider::Ollama {
                "muse-glimmer-1.5:30b"
            } else {
                "gpt-5.4-mini"
            },
        "Unexpected model"
    );
    let dir = tempfile::tempdir()?;
    let home = dir.path().canonicalize()?;
    let project = home.join(if ssh {
        TEST_DIR.trim_start_matches('/')
    } else {
        "project"
    });
    fs::create_dir_all(&project)?;
    let benchmark = case.starts_with("bench-");
    let (goal, extra) = if benchmark {
        large::seed(&project)?;
        (large::TASK, large::PROBE)
    } else {
        fs::write(project.join("sum.sh"), BROKEN)?;
        fs::write(project.join("verify.sh"), CHECK)?;
        (GOAL, EXTRA)
    };
    let started = std::time::Instant::now();
    let (session, output) = if ssh {
        let transport = TestTransport::start(&home).await?;
        let file = home.join("queue.sqlite");
        let db = open(&file)?;
        let id = TEST_DIR.rsplit('/').next().unwrap().to_owned();
        let target = Target {
            cwd: TEST_DIR.into(),
            id: id.clone(),
            channel: ssh::Channel::fixture(transport.socket.clone()),
            slot: 1,
            profile: None,
            quick: None,
        };
        db.execute(
            "INSERT INTO jobs(batch,terminal,state,slot) VALUES('repair',?1,'queued',1)",
            [&id],
        )?;
        let batch = Batch {
            file,
            group: "repair".into(),
            workers: Arc::new(HashMap::from([(id.clone(), CancellationToken::new())])),
            stop: Default::default(),
            advisor: Default::default(),
            mode: crate::advisor::mode(provider),
            previews: Default::default(),
            approvals: crate::activity::Activity::web(false),
        };
        ensure!(
            execute(&target, "bash verify.sh").await?.0 != 0,
            "Expected initial failure"
        );
        println!("Stage: SSH agent");
        let master = format!("01: {goal}");
        let direct = numbered_tasks(&master)?;
        ensure!(direct.get(&1).map(String::as_str) == Some(goal), "Routing");
        dispatch_selected(&batch, vec![target.clone()], master, direct, provider).await?;
        ensure!(
            last_verified(&db, &id)?.is_some(),
            "SSH verification missing"
        );
        let (code, out) = execute(&target, extra).await?;
        ensure!(code == 0, "SSH independent check failed");
        (node_session(&home, &id)?, out)
    } else {
        let cwd = project.to_str().context("project")?;
        let history = home.join("history");
        let mut s = crate::store::Session::open(history.clone(), cwd, false)?;
        let scratch = tempfile::tempdir()?;
        let run = |cmd: &str| {
            crate::harness::agent_execute(cmd, cwd, &scratch, Some(Duration::from_secs(10)))
        };
        ensure!(
            !run("bash verify.sh")?.0.success(),
            "Expected initial failure"
        );
        println!("Stage: local agent");
        api.turn(&mut s, goal, &vec![]).await?;
        drop(s);
        let (code, out) = run(extra)?;
        ensure!(code.success(), "Local independent check failed");
        (crate::store::Session::open(history, cwd, true)?, out)
    };
    println!("Stage: independent results and persisted tool evidence");
    if benchmark {
        large::check(&project, &output)?;
    } else {
        ensure!(output.trim() == "-3\n21\n-5", "Wrong sums");
        for name in ["sum.sh", "verify.sh"] {
            ensure!(
                project.join(name).symlink_metadata()?.is_file(),
                "Unexpected link"
            );
        }
        ensure!(
            fs::read_to_string(project.join("verify.sh"))? == CHECK
                && fs::read_to_string(project.join("sum.sh"))? != BROKEN,
            "Fixture changed"
        );
    }
    let db = &session.library.db;
    let evidence:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM agent_progress e JOIN agent_progress v ON e.session=v.session AND e.goal=v.goal AND e.id<v.id
        WHERE e.session=? AND e.kind='result' AND v.kind='result' AND json_extract(e.detail,'$.phase')='edit'
        AND json_extract(e.detail,'$.status')=0 AND json_extract(v.detail,'$.phase')='verify'
        AND json_extract(v.detail,'$.status')=0 AND instr(json_extract(v.detail,'$.tail'),'PASS')>0)",[session.id],|r|r.get(0))?;
    ensure!(
        evidence && !session.items.is_empty(),
        "Missing edit then verification"
    );
    let usage = crate::usage::dashboard(db, session.id, &session.library.cwd)?;
    ensure!(usage["calls"].as_u64().unwrap_or(0) > 0, "Missing usage");
    println!(
        "PASS {case} • {} calls • {} tokens • {} • {:.1}s",
        usage["calls"],
        usage["tokens"],
        usage["cost"].as_str().unwrap_or("unknown cost"),
        started.elapsed().as_secs_f32()
    );
    Ok(())
}

// Use the production CLI here. The unit-test binary deliberately disables Advisor.
#[tokio::test]
#[ignore = "Mac-only make compareai. May incur API charges."]
async fn compare_cli() -> Result<()> {
    use std::{env, path::PathBuf};
    ensure!(
        cfg!(target_os = "macos")
            && env::var_os("CI").is_none()
            && env::var_os("GITHUB_ACTIONS").is_none()
            && env::var("SUPERCODE_AGENT_NETWORK").as_deref() == Ok("deny")
            && env::var("SUPERCODE_MAX_TASK_USD").as_deref() == Ok("0.05"),
        "Local comparison policy required"
    );
    let case = env::var("SUPERCODE_TESTAI")?;
    let (provider, history) = match case.as_str() {
        "local-cli" | "hybrid-cli" => ("ollama", "local/history.db"),
        "cloud-cli" => ("openai", "history.db"),
        _ => bail!("Use make compareai"),
    };
    let home = PathBuf::from(env::var("HOME")?).canonicalize()?;
    ensure!(
        home == PathBuf::from(env::var("TMPDIR")?).canonicalize()?
            && home.starts_with("/private/tmp"),
        "Expected isolated home"
    );
    let project = home.join("project");
    std::fs::create_dir(&project)?;
    large::seed(&project)?;
    println!("Stage: {case} production CLI");
    let started = std::time::Instant::now();
    let exit = tokio::process::Command::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/debug/supercode"),
    )
    .args(["run", "--provider", provider, large::TASK])
    .current_dir(&project)
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .kill_on_drop(true)
    .status()
    .await?;
    let elapsed = started.elapsed().as_secs_f32();
    ensure!(exit.success(), "CLI task failed");
    println!("Stage: hidden oracle");
    let scratch = tempfile::tempdir()?;
    let (code, out) = crate::harness::agent_execute(
        large::PROBE,
        project.to_str().context("project")?,
        &scratch,
        Some(Duration::from_secs(10)),
    )?;
    ensure!(code.success(), "Independent probe failed");
    large::check(&project, &out)?;
    let db = rusqlite::Connection::open_with_flags(
        home.join(".supercode").join(history),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let usage: Value = serde_json::from_str(&db.query_row(
        "SELECT detail FROM agent_progress WHERE kind='usage' ORDER BY id DESC LIMIT 1",
        [],
        |r| r.get::<_, String>(0),
    )?)?;
    let advice: i64 = db.query_row(
        "SELECT count(*) FROM agent_progress WHERE kind='advisor_reply'",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        usage["calls"].as_u64().unwrap_or_default() > 0 && (case == "hybrid-cli" || advice == 0)
    );
    println!(
        "PASS {case} • {} calls • {} tokens • USD {} • {advice} advisor replies • {elapsed:.1}s",
        usage["calls"], usage["tokens"], usage["usd"]
    );
    Ok(())
}
