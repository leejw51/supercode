// Local, read-only inspection. Never append retrieved output to the model conversation.
use crate::{harness, store::Session, task, usage};
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::fmt::Write;

pub fn command(s: &Session, input: &str, model: &str) -> Option<Result<String>> {
    let args: Vec<_> = input.split_whitespace().collect();
    Some(match args.as_slice() {
        ["/context"] => context(&s.items, model),
        ["/cost"] => cost(s),
        ["/tasks"] => tasks(s),
        ["/tasks", id, worker] => (|| worker_log(s, task_index(id)?, worker_index(worker)?))(),
        ["/tasks", id] => task_index(id).and_then(|i| crate::journal::progress_at(s, Some(i))),
        ["/outputs"] => outputs(&s.items, &[]),
        ["/output", rest @ ..] if !rest.is_empty() => outputs(&s.items, rest),
        ["/output" | "/outputs" | "/context" | "/cost" | "/tasks", ..] => Ok(
            "Usage: /context | /cost | /tasks [N [WORKER]] | /outputs | /output N [OFFSET]".into(),
        ),
        _ => return None,
    })
}

fn context(items: &[Value], model: &str) -> Result<String> {
    let (start, summary) = task::history_start(items);
    let budget = task::context_budget(model)?;
    let mut active = 0;
    let mut raw = 0;
    let mut results = 0;
    for (newer, row) in items[start..]
        .iter()
        .rev()
        .filter(|r| r["type"] != "checkpoint")
        .enumerate()
    {
        let size = row.to_string().len();
        raw += size;
        results += usize::from(row["type"] == "function_call_output");
        active += match harness::preview(row, newer) {
            std::borrow::Cow::Borrowed(_) => size,
            std::borrow::Cow::Owned(v) => v.to_string().len(),
        };
    }
    Ok(format!(
        "History since last summary • {model} • {results} tool results\n{active} / {budget} bytes ({:.1}%) after shortening {raw} bytes. Checkpoint text: {} bytes.\nRoughly {} tokens at 4 bytes per token, excluding system instructions and tools. Use /compact to summarize.",
        active as f64 * 100. / budget as f64,
        summary.len(),
        active.div_ceil(4)
    ))
}

fn cost(s: &Session) -> Result<String> {
    let db = &s.library.db;
    let cwd = &s.library.cwd;
    let mut split = usage::Split::default();
    split.add(db, &[s.id], Some(cwd))?;
    let data = split.view(usage::dashboard(db, s.id, cwd)?);
    let mut out = String::from("Session usage by provider type • estimated cost");
    for name in ["local", "cloud", "unknown", "task"] {
        let v = &data[name];
        if v.is_null() || (name == "unknown" && v["calls"] == 0) {
            continue;
        }
        let label = if name == "task" {
            "Latest task (included above)"
        } else {
            name
        };
        write!(
            out,
            "\n{label} • {} calls • {} tokens • {}{}",
            v["calls"],
            v["tokens"],
            v["cost"].as_str().unwrap_or("unpriced"),
            if v["partial"] == true || v["partialCost"] == true {
                " (partial)"
            } else {
                ""
            }
        )?;
    }
    Ok(out)
}

// Public goal IDs are one-based transcript positions, scoped to session and cwd.
pub fn worker_index(worker: &str) -> Result<usize> {
    match worker {
        "1" => Ok(1),
        "2" => Ok(2),
        _ => bail!("Choose worker 1 or 2"),
    }
}

fn worker_log(s: &Session, goal: i64, worker: usize) -> Result<String> {
    let mut query = s.library.db.prepare(
        "SELECT kind,detail FROM agent_progress
         WHERE session=? AND cwd=? AND goal=? AND kind IN ('worker_started','worker','worker_step')
         AND json_extract(detail,'$.worker')=? ORDER BY id DESC LIMIT 40",
    )?;
    let mut rows = query.query(rusqlite::params![s.id, s.library.cwd, goal, worker as i64])?;
    let mut lines = vec![];
    while let Some(row) = rows.next()? {
        let detail: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
        lines.push(match row.get_ref(0)?.as_str()? {
            "worker_started" => "Started".to_owned(),
            "worker_step" => format!(
                "{} • exit {}",
                detail["phase"].as_str().unwrap_or("bash"),
                detail["status"]
            ),
            _ => if detail["failed"] == true {
                "Stopped"
            } else {
                "Saved"
            }
            .to_owned(),
        });
    }
    ensure!(!lines.is_empty(), "No saved activity for this worker");
    lines.reverse();
    Ok(format!(
        "Task {} • Worker {worker} • latest 40 events\n{}",
        goal + 1,
        lines.join("\n")
    ))
}

pub fn task_index(id: &str) -> Result<i64> {
    let index = id.trim_start_matches('#').parse::<i64>()?;
    ensure!(index > 0, "Use a positive ID from /tasks");
    Ok(index - 1)
}

fn tasks(s: &Session) -> Result<String> {
    let mut q = s.library.db.prepare(
        "SELECT p.goal,p.kind,t.commands FROM agent_progress p JOIN
        (SELECT max(id) latest,sum(kind='started') commands FROM agent_progress
         WHERE session=?1 AND cwd=?2 GROUP BY goal ORDER BY latest DESC LIMIT 20) t
         ON p.id=t.latest ORDER BY p.id DESC",
    )?;
    let mut out = String::from("Recent goals • last recorded event • commands started");
    let mut rows = q.query(rusqlite::params![s.id, s.library.cwd])?;
    while let Some(r) = rows.next()? {
        let i = usize::try_from(r.get::<_, i64>(0)?)?;
        let title = s
            .items
            .get(i)
            .filter(|v| v["role"] == "user")
            .map(task::text)
            .unwrap_or_default();
        let title: String = title.chars().filter(|c| !c.is_control()).take(80).collect();
        write!(
            out,
            "\n#{} • {} • {} • {title}",
            i + 1,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?
        )?;
    }
    Ok(out)
}

fn outputs(items: &[Value], args: &[&str]) -> Result<String> {
    let mut saved = items
        .iter()
        .filter(|r| r["type"] == "function_call_output")
        .enumerate();
    if args.is_empty() {
        let mut out = String::from("Saved results • /output N [OFFSET]");
        let all: Vec<_> = saved.collect();
        for (i, r) in all.into_iter().rev().take(20) {
            write!(
                out,
                "\n#{} • {} bytes",
                i + 1,
                r["output"].as_str().unwrap_or_default().len()
            )?;
        }
        return Ok(out);
    }
    let usage = "Usage: /output N [OFFSET]";
    let Ok(n) = args[0].parse::<usize>() else {
        bail!(usage)
    };
    let Ok(offset) = args.get(1).unwrap_or(&"0").parse::<usize>() else {
        bail!(usage)
    };
    ensure!(n > 0 && args.len() <= 2, usage);
    let Some((_, row)) = saved.nth(n - 1) else {
        bail!("No saved result #{n}")
    };
    let text = row["output"].as_str().unwrap_or_default();
    ensure!(
        offset <= text.len() && offset <= text.chars().count(),
        "Offset past end of result"
    );
    let mut chars = text.chars().skip(offset);
    let mut page: String = chars.by_ref().take(4096).collect();
    page.retain(|c| !c.is_control() || matches!(c, '\n' | '\t'));
    if chars.next().is_some() {
        write!(page, "\nNext: /output {n} {}", offset + 4096)?;
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Api, Provider, checkpoint::local};
    use serde_json::json;

    #[test]
    fn local_inspection_survives_reopen_without_amending_history() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = |resume| Session::open(dir.path().into(), "demo", resume);
        let mut s = open(false)?;
        s.items = vec![
            json!({"role":"user","content":"build"}),
            json!({"type":"function_call_output","call_id":"a","output":format!("{}tail","한".repeat(4096))}),
        ];
        s.save(0)?;
        for (id, cwd, kind) in [
            (s.id, "demo", "done"),
            (s.id, "other", "foreign"),
            (open(false)?.id, "demo", "foreign"),
        ] {
            s.library.db.execute(
                "INSERT INTO agent_progress(session,cwd,goal,kind,detail) VALUES(?,?,0,?,'{}')",
                rusqlite::params![id, cwd, kind],
            )?;
        }
        drop(s);
        let s = open(true)?;
        let run = |cmd| local(&s, cmd).unwrap();
        let goals = run("/tasks")?;
        assert!(goals.contains("done") && goals.contains("build") && !goals.contains("foreign"));
        assert!(run("/context")?.contains("1 tool results"));
        assert!(run("/cost")?.contains("0 calls"));
        assert!(!run("/outputs")?.contains("tail"));
        assert!(run("/output 1")?.ends_with("/output 1 4096"));
        assert_eq!(run("/output 1 4096")?, "tail");
        assert!(run("/output 0").is_err());
        assert!(run("/output 1 bad").is_err());
        assert_eq!(open(true)?.items.len(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn shorten_before_requesting_a_summary() -> Result<()> {
        let api = Api {
            provider: Provider::Ollama,
            client: crate::Client::builder().no_proxy().build()?,
            key: None,
            model: "mock".into(),
            url: "invalid".into(),
            h3: false,
        };
        let mut rows = vec![
            json!({"role":"user","content":"retain"}),
            json!({"role":"user","content":"run"}),
            json!({"type":"function_call","call_id":"a"}),
            json!({"type":"function_call_output","call_id":"a","output":format!("head{}tail","한".repeat(100000))}),
        ];
        rows.extend((0..6).map(|_| json!({"role":"user","content":"next"})));
        let original = rows.clone();
        let sent = task::context(&api, &mut rows).await?;
        assert_eq!(sent[0], original[0]);
        assert_eq!(sent[2]["call_id"], sent[3]["call_id"]);
        let preview = sent[3]["output"].as_str().unwrap();
        assert!(preview.starts_with("head") && preview.ends_with("tail") && preview.len() < 4000);
        assert_eq!(rows, original);
        assert_eq!(*harness::preview(&rows[3], 5), rows[3]);
        rows.push(json!({"type":"checkpoint","offset":1,"summary":"stale"}));
        rows.push(json!({"role":"user","content":"/compact"}));
        rows.push(json!({"type":"message","role":"assistant","content":[{"text":"new summary"}]}));
        rows.push(json!({"role":"user","content":"resume"}));
        assert_eq!(task::history_start(&rows), (rows.len() - 3, ""));
        assert_eq!(task::context(&api, &mut rows).await?.len(), 3);
        Ok(())
    }
}
