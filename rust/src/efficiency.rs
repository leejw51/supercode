// Work only on a request copy of the account's SQLite transcript. Never assume
// a remote filesystem stayed unchanged between calls, even for a single turn.
use serde_json::{Value, json};
use std::collections::HashMap;

fn read_range(command: &str) -> Option<(&str, usize)> {
    let words: Vec<_> = command.split_whitespace().collect();
    let (file, line) = match words.as_slice() {
        ["cat", f] | ["cat", "--", f] => (*f, 1),
        ["sed", "-n", expr, f] => {
            let (a, b) = expr
                .trim_matches(['\'', '"'])
                .strip_suffix('p')?
                .split_once(',')?;
            let first = a.parse::<usize>().ok()?;
            if first == 0 || b.parse::<usize>().ok()? < first {
                return None;
            }
            (*f, first)
        }
        _ => return None,
    };
    let file = file.strip_prefix("./").unwrap_or(file);
    (!file.starts_with(['-', '/'])
        && file.split('/').all(|s| !matches!(s, "" | ".." | "."))
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b)))
    .then_some((file, line))
}

fn delta(previous: &str, current: &str, start: usize, base: usize) -> Option<String> {
    let before: Vec<_> = previous.split_inclusive('\n').collect();
    let after: Vec<_> = current.split_inclusive('\n').collect();
    let offset = start.checked_sub(base)?;
    let slice = before.get(offset..offset.checked_add(after.len())?)?;
    let mut changes = String::new();
    for (i, (a, b)) in slice.iter().zip(&after).enumerate() {
        if a != b {
            changes.push_str(&format!("{}: {b}", start.checked_add(i)?));
            if changes.len() > current.len() / 2 {
                return None;
            }
        }
    }
    let end = start.checked_add(after.len())?.checked_sub(1)?;
    let msg = if changes.is_empty() {
        format!("Lines {start}-{end} unchanged from earlier read. Use that source.")
    } else {
        format!(
            "Lines {start}-{end} compared to earlier read. Only changed lines follow:\n{changes}"
        )
    };
    (msg.len() < current.len()).then_some(msg)
}

pub fn compress(rows: &mut [Value]) {
    let mut commands = HashMap::new();
    let mut originals = HashMap::<String, (usize, String)>::new();
    let mut recent = rows
        .iter()
        .filter(|r| r["type"] == "function_call_output")
        .count();
    for row in rows {
        let Some(id) = row["call_id"].as_str() else {
            continue;
        };
        if row["type"] == "function_call" && row["name"] == "bash" {
            if let Some(raw) = row["arguments"].as_str()
                && let Ok(args) = serde_json::from_str::<Value>(raw)
            {
                commands.insert(id.to_owned(), args);
            }
            continue;
        }
        if row["type"] != "function_call_output" {
            continue;
        }
        recent = recent.saturating_sub(1);
        let Some(args) = commands.remove(id) else {
            continue;
        };
        let Some(body) = row["output"]
            .as_str()
            .and_then(|s| s.strip_prefix("exit status: 0\n"))
        else {
            continue;
        };
        if !matches!(args["phase"].as_str(), Some("inspect" | "edit" | "debug")) {
            continue;
        }
        if recent >= 2 && body.len() > 4096 {
            let head = &body[..body.floor_char_boundary(700)];
            let tail = &body[body.ceil_char_boundary(body.len() - 900)..];
            row["output"] = json!(format!(
                "exit status: 0\n{head}\n[older output shortened, {} bytes total]\n{tail}",
                body.len()
            ));
            continue;
        }
        if args["phase"] == "inspect"
            && let Some((file, start)) = args["command"].as_str().and_then(read_range)
            && !body.is_empty()
            && !body.contains("[older output shortened]")
            && body.len() < 32000
        {
            if let Some((base, previous)) = originals.get(file)
                && let Some(msg) = delta(previous, body, start, *base)
            {
                row["output"] = json!(format!("exit status: 0\n{msg}"));
            } else {
                originals.insert(file.into(), (start, body.into()));
            }
        }
    }
}

pub fn file_read(cmd: &str) -> Option<&str> {
    read_range(cmd).map(|v| v.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_only_visible_lines() {
        let old = "original line of source\n".repeat(16);
        let new = old.replacen("original", "updated", 1);
        assert!(delta(&old, &new, 1, 1).unwrap().contains("1: updated"));
        assert!(delta(&old, &old, 1, 1).unwrap().contains("unchanged"));
        assert!(delta(&old, &new, 2, 1).is_none());
        assert_eq!(
            read_range("sed -n '3,8p' ./src/main.rs"),
            Some(("src/main.rs", 3))
        );
        assert!(read_range("cat file; echo secret").is_none());
    }
    #[test]
    fn preserve_evidence_and_failures() {
        let mut rows = vec![];
        for (id, phase, status) in [
            (1, "verify", 0),
            (2, "debug", 1),
            (3, "inspect", 0),
            (4, "edit", 0),
            (5, "debug", 0),
        ] {
            rows.push(json!({"type":"function_call","name":"bash","call_id":id.to_string(),"arguments":json!({"phase":phase,"command":"ls"}).to_string()}));
            rows.push(json!({"type":"function_call_output","call_id":id.to_string(),"output":format!("exit status: {status}\n{}", "한글".repeat(1000))}));
        }
        let saved = rows.clone();
        compress(&mut rows);
        assert_ne!(rows[5], saved[5]);
        assert_eq!(rows[..5], saved[..5]);
        assert_eq!(rows[6..], saved[6..]);
    }
}

// Only numeric counters leave the journal. Group by the turn's engine marker
// so that a resumed goal doesn't double count the previous execution.
pub fn performance(
    db: &rusqlite::Connection,
    session: Option<i64>,
    cwd: Option<&str>,
) -> rusqlite::Result<Vec<Value>> {
    let mut stmt=db.prepare_cached(
    "WITH latest AS (
       SELECT max(id) AS first_id FROM agent_progress WHERE kind='engine'
       AND (?1 IS NULL OR session=?1) AND (?2 IS NULL OR cwd=?2)
       GROUP BY json_extract(detail,'$.slot')
     )
     SELECT json_extract(e.detail,'$.slot') slot,
       sum(coalesce(json_extract(p.detail,'$.ai_ms'),0)),
       sum(coalesce(json_extract(p.detail,'$.queue_ms'),0)),
       sum(coalesce(json_extract(p.detail,'$.bash_ms'),0)),
       sum(CASE WHEN p.kind='usage' THEN coalesce(json_extract(p.detail,'$.last.total'),0) ELSE 0 END),
       sum(CASE WHEN p.kind='usage' THEN coalesce(json_extract(p.detail,'$.last.input'),0) ELSE 0 END),
       sum(CASE WHEN p.kind='usage' THEN coalesce(json_extract(p.detail,'$.last.cached'),0) ELSE 0 END),
       sum(p.kind='repeat' OR p.kind='replan'),sum(p.kind='usage')
     FROM latest l JOIN agent_progress e ON e.id=l.first_id
       JOIN agent_progress p ON p.session=e.session AND p.cwd=e.cwd AND p.goal=e.goal AND p.id>=e.id
     WHERE p.kind IN ('engine','timing','result','usage','repeat','replan')
     GROUP BY e.id ORDER BY slot LIMIT 64")?;
    stmt.query_map(rusqlite::params![session,cwd], |r|{
        let input=r.get::<_,i64>(5)?;
        let cached=r.get::<_,i64>(6)?;
        Ok(json!({"slot":r.get::<_,Option<i64>>(0)?,"ai":r.get::<_,i64>(1)?,"queue":r.get::<_,i64>(2)?,"bash":r.get::<_,i64>(3)?,"tokens":r.get::<_,i64>(4)?,"cache":if input>0{Some(100.0*cached as f64/input as f64)}else{None},"repeats":r.get::<_,i64>(7)?,"calls":r.get::<_,i64>(8)?}))
    })?.collect()
}

pub fn nodes(dir: &std::path::Path) -> rusqlite::Result<Vec<Value>> {
    let path = dir.join("agent-history/history.db");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    performance(&db, None, None)
}

#[test]
fn metrics_are_turn_scoped_and_exclude_private_fields() -> rusqlite::Result<()> {
    let db = rusqlite::Connection::open_in_memory()?;
    db.execute_batch(r#"CREATE TABLE agent_progress(id INTEGER PRIMARY KEY,session INTEGER,cwd TEXT,goal INTEGER,kind TEXT,detail TEXT);
    INSERT INTO agent_progress(session,cwd,goal,kind,detail) VALUES
    (1,'private',1,'engine','{"slot":1}'),
    (1,'private',1,'timing','{"ai_ms":300}'),
    (1,'private',1,'engine','{"slot":1}'),
    (1,'private',1,'timing','{"ai_ms":22}'),
    (1,'private',1,'result','{"bash_ms":3,"tail":"secret"}'),
    (1,'private',1,'usage','{"last":{"total":9,"input":8,"cached":2}}'),
    (1,'private',1,'usage','{"last":{"total":12,"input":8,"cached":6}}'),
    (2,'other',2,'engine','{"slot":2}');"#)?;
    let rows = performance(&db, Some(1), Some("private"))?;
    assert_eq!(
        rows,
        vec![
            json!({"slot":1,"ai":22,"bash":3,"queue":0,"calls":2,"tokens":21,"cache":50.0,"repeats":0})
        ]
    );
    assert_eq!(performance(&db, None, None)?.len(), 2);
    assert!(performance(&db, Some(1), Some("other"))?.is_empty());
    Ok(())
}

#[test]
fn reread_respects_file_and_range_and_never_uses_clipped_sources() {
    let mut rows = Vec::new();
    let original = "stable contents of one line\n".repeat(12);
    for (n, (cmd, source)) in [
        ("cat file", original.clone()),
        ("sed -n '1,12p' file", original.replacen("stable", "new", 1)),
        ("cat other", original.clone()),
        (
            "cat third",
            original.replace("stable", "… [older output shortened] …"),
        ),
        ("cat third", original.clone()),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(json!({"type":"function_call","name":"bash","call_id":n.to_string(),"arguments":json!({"command":cmd,"phase":"inspect"}).to_string()}));
        rows.push(json!({"type":"function_call_output","call_id":n.to_string(),"output":format!("exit status: 0\n{source}")}));
    }
    let before = rows.clone();
    compress(&mut rows);
    assert!(rows[3]["output"].as_str().unwrap().contains("1: new"));
    assert_eq!(rows[4..], before[4..]);
}

#[test]
fn run_only_accepts_execution_evidence() -> anyhow::Result<()> {
    for (command, expected) in [
        ("cargo build", false),
        ("cargo run", true),
        ("ls", false),
        ("make run", true),
    ] {
        let mut t = crate::task::Task::new("run", &[]);
        t.command(command)?;
        t.result("id", "verify", true, "ok", false);
        assert_eq!(t.is_launcher() && t.has_verification(), expected);
    }
    assert!(crate::program::test_command("cargo build && cargo test -q"));
    assert!(!crate::program::test_command("cargo run -- test"));
    Ok(())
}
