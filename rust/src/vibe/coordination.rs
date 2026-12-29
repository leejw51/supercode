// Dependencies only gate execution. Sharing a JSON result requires a separate approval.
use super::{Batch, Target, open};
use anyhow::{Result, ensure};
use rusqlite::params;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use tokio::sync::watch;

pub(super) type Dependencies = HashMap<u64, Vec<u64>>;

pub(super) fn dependencies(plan: &Value, active: HashSet<u64>) -> Result<Dependencies> {
    let edges: Vec<[u64; 2]> = match plan.get("dependencies") {
        Some(raw) => serde_json::from_value(raw.clone())?,
        None => vec![],
    };
    let mut graph = Dependencies::new();
    for [child, parent] in edges {
        ensure!(
            active.contains(&child) && active.contains(&parent),
            "Unknown or idle dependency"
        );
        let parents = graph.entry(child).or_default();
        ensure!(
            child != parent && !parents.contains(&parent),
            "Invalid dependency"
        );
        parents.push(parent);
    }
    if let Some(value) = plan.get("integration") {
        let slot = value.as_u64().filter(|s| active.contains(s));
        ensure!(
            active.len() > 1 && slot.is_some(),
            "Invalid integration slot"
        );
        let slot = slot.unwrap();
        let parents = graph.entry(slot).or_default();
        *parents = active.iter().copied().filter(|s| *s != slot).collect();
        parents.sort_unstable();
    }
    // Reject the entire plan before any worker starts, including independent roots.
    let mut pending = active;
    while !pending.is_empty() {
        let ready = pending.iter().copied().find(|slot| {
            graph
                .get(slot)
                .is_none_or(|parents| parents.iter().all(|p| !pending.contains(p)))
        });
        let Some(slot) = ready else {
            anyhow::bail!("Cyclic dependencies")
        };
        pending.remove(&slot);
    }
    Ok(graph)
}

impl Batch {
    pub(super) fn save_plan(
        &self,
        targets: &[Target],
        tasks: &[Option<String>],
        graph: &Dependencies,
        integration: Option<u64>,
    ) -> Result<()> {
        ensure!(targets.len() == tasks.len(), "Incomplete plan");
        let mut db = open(&self.file)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (target, task) in targets.iter().zip(tasks) {
            let parents = graph
                .get(&target.slot)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let state = match task {
                None => "idle",
                Some(_) if !parents.is_empty() => "waiting",
                Some(_) => "queued",
            };
            ensure!(tx.execute(
                "UPDATE jobs SET state=?1,slot=?2,prerequisites=?3,integration=?6,seq=seq+1,updated=unixepoch()
                 WHERE batch=?4 AND terminal=?5 AND state='queued'",
                params![state,i64::try_from(target.slot)?,serde_json::to_string(parents)?,self.group,target.id,integration==Some(target.slot)],
            )? == 1, "Inactive job");
            if let Some(task) = task {
                tx.execute(
                    "INSERT INTO node_context(batch,terminal,assignment) VALUES(?1,?2,?3)
                     ON CONFLICT(batch,terminal) DO UPDATE SET assignment=excluded.assignment",
                    params![self.group, target.id, task],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

// A single watch snapshot avoids lost wakeups when workers finish before a
// dependent starts waiting. No inference permit is held while waiting.
pub(super) async fn ready(
    mut outcomes: watch::Receiver<HashMap<u64, bool>>,
    parents: &[u64],
) -> bool {
    outcomes
        .wait_for(|states| {
            parents.iter().any(|p| states.get(p) == Some(&false))
                || parents.iter().all(|p| states.contains_key(p))
        })
        .await
        .is_ok_and(|states| parents.iter().all(|p| states.get(p) == Some(&true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validate_graph_before_dispatch() {
        let active = HashSet::from([1, 3, 64]);
        assert!(dependencies(&json!({}), active.clone()).unwrap().is_empty());
        let plan = json!({"dependencies":[[64,1],[64,3],[3,1]]});
        assert_eq!(dependencies(&plan, active.clone()).unwrap()[&64], [1, 3]);
        for invalid in [
            json!([[1, 1]]),
            json!([[1, 2]]),
            json!([[1, 3], [1, 3]]),
            json!([[1, 3], [3, 1]]),
            json!([[1, 3], [3, 64], [64, 1]]),
            json!([[1]]),
            json!(null),
        ] {
            assert!(dependencies(&json!({"dependencies":invalid}), active.clone()).is_err());
        }
    }

    #[test]
    fn integration_waits_for_every_active_slot() {
        let active = HashSet::from([1, 3, 64]);
        let plan = json!({"dependencies":[[3,1]],"integration":64});
        assert_eq!(dependencies(&plan, active.clone()).unwrap()[&64], [1, 3]);
        for invalid in [
            json!({"integration":2}),
            json!({"integration":"1"}),
            json!({"integration":1,"dependencies":[[3,1]]}),
        ] {
            assert!(dependencies(&invalid, active.clone()).is_err());
        }
        assert!(dependencies(&plan, HashSet::from([64])).is_err());
        assert!(dependencies(&json!({"integration":64}), HashSet::from([64])).is_err());
    }

    #[tokio::test]
    async fn verifies_all_parents_and_propagates_failure() {
        let (tx, _) = watch::channel(HashMap::from([(1, true)]));
        assert!(ready(tx.subscribe(), &[]).await);
        let mut wait = Box::pin(ready(tx.subscribe(), &[1, 3]));
        assert!(
            std::future::poll_fn(|cx| std::task::Poll::Ready(wait.as_mut().poll(cx).is_pending()))
                .await
        );
        tx.send_modify(|s| {
            s.insert(3, true);
        });
        assert!(wait.await);
        tx.send_modify(|s| {
            s.insert(4, false);
        });
        assert!(!ready(tx.subscribe(), &[1, 4, 5]).await);
    }
}

// Retry the latest batch, or the latest task on a specific connected terminal.
// Never transfer approval, dependency state or a command to a different GUID.
pub(super) fn retry(
    db: &rusqlite::Connection,
    goal: &str,
    list: &[Value],
) -> Result<Option<HashMap<u64, String>>> {
    let mut words = goal.split_whitespace();
    if words.next() != Some("/retry") {
        return Ok(None);
    }
    let only = words.next().map(str::parse::<u64>).transpose()?;
    ensure!(
        words.next().is_none() && only.is_none_or(|n| (1..=64).contains(&n)),
        "Use /retry or /retry 02"
    );
    let mut tasks = HashMap::new();
    let mut query=db.prepare("SELECT j.state,j.prerequisites,j.integration,n.assignment,
          EXISTS(SELECT 1 FROM jobs child JOIN json_each(child.prerequisites) edge
                 WHERE child.batch=j.batch AND edge.value=j.slot)
        FROM jobs j
        LEFT JOIN node_context n USING(batch,terminal)
        WHERE j.terminal=?1 AND j.state!='idle' AND (?2 OR j.batch=(SELECT batch FROM jobs ORDER BY rowid DESC LIMIT 1))
        ORDER BY j.rowid DESC LIMIT 1")?;
    for (i, item) in list.iter().enumerate() {
        let slot = item["slot"].as_u64().unwrap_or(i as u64 + 1);
        if only.is_some_and(|n| n != slot) {
            continue;
        }
        let mut rows = query.query(params![item["id"].as_str(), only.is_some()])?;
        let Some(row) = rows.next()? else { continue };
        if !matches!(
            row.get::<_, String>(0)?.as_str(),
            "failed" | "interrupted" | "review required"
        ) {
            continue;
        }
        ensure!(
            row.get::<_, String>(1)? == "[]"
                && !row.get::<_, bool>(2)?
                && !row.get::<_, bool>(4)?,
            "Node {slot:02} requires a new dependency plan"
        );
        let Some(task) = row.get::<_, Option<String>>(3)? else {
            continue;
        };
        ensure!(
            !task.ends_with(super::handoff::EXPORT),
            "Create a new handoff plan for node {slot:02}"
        );
        ensure!(tasks.insert(slot, task).is_none(), "Duplicate node");
    }
    ensure!(
        !tasks.is_empty(),
        "No unfinished independent task on the selected connected nodes"
    );
    Ok(Some(tasks))
}

#[test]
fn retry_follows_identity_and_skips_finished_nodes() -> Result<()> {
    use serde_json::json;
    let dir = tempfile::tempdir()?;
    let db = open(&dir.path().join("queue.sqlite"))?;
    let list = [json!({"id":"a","slot":2}), json!({"id":"b","slot":1})];
    for (id, state) in [("a", "interrupted"), ("b", "verified")] {
        db.execute(
            "INSERT INTO jobs(batch,terminal,state) VALUES('g',?1,?2)",
            params![id, state],
        )?;
        db.execute(
            "INSERT INTO node_context(batch,terminal,assignment) VALUES('g',?1,?1)",
            [id],
        )?;
    }
    assert_eq!(
        retry(&db, "/retry", &list)?.unwrap(),
        HashMap::from([(2, "a".into())])
    );
    assert!(retry(&db, "/retry 01", &list).is_err());
    assert!(retry(&db, "/retry 02", &list)?.is_some());
    db.execute("UPDATE jobs SET prerequisites='[1]' WHERE terminal='a'", [])?;
    assert!(retry(&db, "/retry 02", &list).is_err());
    assert!(retry(&db, "run", &list)?.is_none());
    Ok(())
}
