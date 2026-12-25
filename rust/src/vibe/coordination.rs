// Only verification status crosses a node boundary. No files or tool output are shared.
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
