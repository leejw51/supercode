use super::*;

pub(super) fn clear_node(dir: &std::path::Path, file: &std::path::Path, id: &str) -> Result<()> {
    let mut library = crate::library::Library::open(&dir.join("agent-history"), "")?;
    library.db.execute(
        "ATTACH DATABASE ? AS queue",
        [file.to_str().context("Invalid queue path")?],
    )?;
    let tx = library
        .db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let key = format!("ssh://{id}");
    tx.execute("DELETE FROM main.pending_events WHERE event_id IN
        (SELECT rowid FROM main.events WHERE session IN (SELECT id FROM main.sessions WHERE cwd=?))", [&key])?;
    for table in ["events", "records", "agent_progress"] {
        tx.execute(&format!("DELETE FROM main.{table} WHERE session IN (SELECT id FROM main.sessions WHERE cwd=?)"), [&key])?;
    }
    tx.execute("DELETE FROM queue.scrollback WHERE stream=?", [id])?;
    tx.execute("DELETE FROM queue.node_context WHERE terminal=?", [id])?;
    tx.execute(
        "DELETE FROM queue.handoffs WHERE sender=?1 OR recipient=?1",
        [id],
    )?;
    tx.commit()?;
    Ok(())
}

// A Master turn owns a queue batch plus events in each participating node's
// history. Both databases live under the same account. Commit both or neither.
pub(super) fn revise(dir: &std::path::Path, file: &std::path::Path, v: &Value) -> Result<()> {
    let seq = v["seq"].as_i64().context("Missing prompt")?;
    let rewind = match v["operation"].as_str() {
        Some("rewind") => true,
        Some("remove") => false,
        _ => bail!("Unknown history action"),
    };
    let mut library = crate::library::Library::open(&dir.join("agent-history"), "")?;
    library.db.execute(
        "ATTACH DATABASE ? AS queue",
        [file.to_str().context("Invalid queue path")?],
    )?;
    let tx = library
        .db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("SELECT version FROM queue.scrollback_epoch", [], |r| {
        r.get(0)
    })?;
    let latest: i64 = tx.query_row(
        "SELECT coalesce(max(seq),0) FROM queue.scrollback WHERE stream='master'",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        v["version"] == version && v["latest"] == latest,
        "Master history changed. Refresh first."
    );
    // The prompt and master_goals rows have always been inserted in the same transaction.
    let prompts=tx.prepare("SELECT seq,body FROM queue.scrollback WHERE stream='master' AND substr(body,1,2)='❯ ' ORDER BY seq")?
        .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let goals = tx
        .prepare("SELECT batch,goal FROM queue.master_goals ORDER BY rowid")?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        prompts.len() == goals.len()
            && prompts
                .iter()
                .zip(&goals)
                .all(|(p, g)| p.1.strip_prefix("❯ ") == Some(g.1.as_str())),
        "Master history mismatch"
    );
    let index = prompts
        .iter()
        .position(|p| p.0 == seq)
        .context("Unknown Master prompt")?;
    let end = if rewind { goals.len() } else { index + 1 };
    let batches: HashSet<_> = goals[index..end].iter().map(|g| g.0.as_str()).collect();
    let sessions = tx
        .prepare("SELECT id,cwd FROM main.sessions WHERE cwd LIKE 'ssh://%'")?
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, key) in sessions {
        let terminal = &key[6..];
        let assignments=tx.prepare("SELECT batch,assignment FROM queue.node_context WHERE terminal=? AND assignment IS NOT NULL ORDER BY rowid")?
            .query_map([terminal],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if !assignments.iter().any(|a| batches.contains(a.0.as_str())) {
            continue;
        }
        let items = crate::store::packed_items(&tx, id)?;
        let mut selected = vec![false; items.len()];
        // Older events lack a batch ID. Match their exact assignment in order.
        let tagged: HashSet<_> = items
            .iter()
            .filter_map(|r| r["_sc_batch"].as_str())
            .collect();
        let mut older = &assignments[..];
        let mut until = items.len();
        for (i, item) in items.iter().enumerate().rev() {
            if let Some(batch) = item["_sc_batch"].as_str() {
                selected[i] = batches.contains(batch);
                until = i;
            } else if item["role"] == "user" {
                let text = crate::task::text(item);
                if let Some(pos) = older
                    .iter()
                    .rposition(|a| a.1 == text && !tagged.contains(a.0.as_str()))
                {
                    selected[i..until].fill(batches.contains(older[pos].0.as_str()));
                    older = &older[..pos];
                }
                until = i;
            }
        }
        crate::store::remove_events(&tx, id, &items, |i, _| selected[i])?;
    }
    for batch in batches {
        for table in ["handoffs", "events", "node_context", "master_goals", "jobs"] {
            tx.execute(&format!("DELETE FROM queue.{table} WHERE batch=?"), [batch])?;
        }
    }
    let limit = prompts.get(end).map(|p| p.0);
    tx.execute(
        "DELETE FROM queue.scrollback WHERE stream='master' AND seq>=?1 AND (?2 IS NULL OR seq<?2)",
        params![seq, limit],
    )?;
    tx.execute("UPDATE queue.scrollback_epoch SET version=version+1", [])?;
    tx.commit()?;
    Ok(())
}

#[test]
fn context_master_revises_only_linked_node_turns() -> Result<()> {
    for operation in ["rewind", "remove"] {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let file = dir.join("queue.sqlite");
        let db = open(&file)?;
        for batch in ["a", "b", "c"] {
            db.execute(
                "INSERT INTO master_goals(batch,goal) VALUES(?,'run')",
                [batch],
            )?;
            db.execute(
                "INSERT INTO scrollback(stream,body) VALUES('master','❯ run'),('master','done')",
                [],
            )?;
            for node in ["one", "two"] {
                if node == "two" && batch != "a" {
                    continue;
                }
                db.execute(
                    "INSERT INTO jobs(batch,terminal,state) VALUES(?,?,'verified')",
                    (batch, node),
                )?;
                db.execute(
                    "INSERT INTO node_context(batch,terminal,assignment) VALUES(?,?,'run')",
                    (batch, node),
                )?;
                let mut s = node_session(dir, node)?;
                if batch != "a" {
                    s.batch = Some(batch.into());
                }
                let start = s.items.len();
                s.items.push(json!({"role":"user","content":"run"}));
                s.items
                    .push(json!({"type":"message","role":"assistant","content":[{"text":batch}]}));
                s.save(start)?;
            }
        }
        let version: i64 =
            db.query_row("SELECT version FROM scrollback_epoch", [], |r| r.get(0))?;
        let req = json!({"operation":operation,"seq":3,"latest":6,"version":version});
        revise(dir, &file, &req)?;
        assert!(revise(dir, &file, &req).is_err());
        let s = node_session(dir, "one")?;
        let count = if operation == "rewind" { 2 } else { 4 };
        assert_eq!(s.items.len(), count);
        assert_eq!(s.items[1]["content"][0]["text"], "a");
        if count == 4 {
            assert_eq!(s.items[3]["content"][0]["text"], "c");
        }
        assert_eq!(node_session(dir, "two")?.items.len(), 2);
        assert_eq!(
            db.query_row("SELECT count(*) FROM scrollback", [], |r| r
                .get::<_, i64>(0))?,
            count as i64
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM jobs WHERE batch='b'", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
    }
    Ok(())
}

#[test]
fn clear_one_node_leaves_peer_and_master_context() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let file = dir.join("queue.sqlite");
    let db = open(&file)?;
    db.execute("INSERT INTO master_goals VALUES('batch','goal')", [])?;
    for id in ["one", "two"] {
        db.execute(
            "INSERT INTO jobs(batch,terminal,state) VALUES('batch',?,'verified')",
            [id],
        )?;
        db.execute(
            "INSERT INTO node_context(batch,terminal,assignment) VALUES('batch',?1,?1)",
            [id],
        )?;
        let mut s = node_session(dir, id)?;
        s.items.push(json!({"role":"user","content":id}));
        s.save(0)?;
    }
    clear_node(dir, &file, "one")?;
    assert!(node_session(dir, "one")?.items.is_empty());
    assert_eq!(node_session(dir, "two")?.items[0]["content"], "two");
    assert_eq!(
        db.query_row("SELECT group_concat(terminal) FROM node_context", [], |r| r
            .get::<_, String>(0))?,
        "two"
    );
    assert_eq!(
        db.query_row("SELECT goal FROM master_goals", [], |r| r
            .get::<_, String>(0))?,
        "goal"
    );
    Ok(())
}
