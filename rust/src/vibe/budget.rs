// Master planning, workers and advisors consume the same request allowance.
use super::open;
use crate::usage::{Counts, Split, Totals};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Mutex, OwnedMutexGuard, Semaphore, SemaphorePermit};

tokio::task_local! {pub(super) static ACTIVE: Arc<Budget>;}

#[derive(Default)]
pub(super) struct Budget {
    file: PathBuf,
    group: String,
    requests: Option<u64>,
    tokens: Option<u64>,
    usd: Option<f64>,
    gate: Arc<Mutex<()>>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Ledger {
    #[serde(flatten)]
    all: Totals,
    #[serde(default)]
    sources: Split,
}

impl Budget {
    pub(super) fn new(file: PathBuf, group: String) -> Result<Arc<Self>> {
        fn read<T: std::str::FromStr>(name: &str) -> Result<Option<T>> {
            std::env::var(name)
                .ok()
                .map(|s| {
                    s.parse::<T>()
                        .ok()
                        .with_context(|| format!("Invalid {name}"))
                })
                .transpose()
        }
        Ok(Arc::new(Self {
            file,
            group,
            requests: read("SUPERCODE_MAX_REQUESTS")?,
            tokens: read("SUPERCODE_MAX_TASK_TOKENS")?,
            usd: read("SUPERCODE_MAX_TASK_USD")?,
            ..Default::default()
        }))
    }

    fn reserve(&self, model: Option<&str>) -> Result<()> {
        let mut db = open(&self.file)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (attempts, totals) = load(&tx, &self.group)?;
        ensure!(
            self.requests.is_none_or(|n| attempts < n),
            "Master request limit reached"
        );
        if let Some(limit) = self.tokens {
            totals.all.check_tokens(limit)?;
        }
        if let Some(limit) = self.usd {
            totals.all.check_budget(limit, model)?;
        }
        tx.execute(
            "INSERT INTO batch_usage(batch,attempts) VALUES(?1,1)
            ON CONFLICT(batch) DO UPDATE SET attempts=attempts+1",
            [&self.group],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn record(&self, counts: Counts) -> Result<()> {
        let mut db = open(&self.file)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (_, mut totals) = load(&tx, &self.group)?;
        totals.all.accumulate(counts);
        totals.sources.accumulate(counts);
        tx.execute(
            "INSERT INTO batch_usage(batch,totals) VALUES(?1,?2)
            ON CONFLICT(batch) DO UPDATE SET totals=excluded.totals",
            params![self.group, serde_json::to_string(&totals)?],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn load(db: &Connection, group: &str) -> Result<(u64, Ledger)> {
    let row: Option<(i64, Option<String>)> = db
        .query_row(
            "SELECT attempts,totals FROM batch_usage WHERE batch=?",
            [group],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (attempts, raw) = row.unwrap_or_default();
    Ok((
        attempts.try_into()?,
        raw.map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default(),
    ))
}

pub(super) fn view(db: &Connection, group: &str) -> Result<Value> {
    let (attempts, totals) = load(db, group)?;
    Ok(
        json!({"attempts":attempts,"reported":totals.all.view(),"sources":totals.sources.view(Value::Null)}),
    )
}

// With metered thresholds only one billable estimate is outstanding at a time.
// The provider reports actual usage after a request, so the final call can overshoot.
// Hold an inference slot only during a provider request. A worker waiting
// for a person, an SSH command or a dependency must leave capacity for others.
static INFERENCE: Semaphore = Semaphore::const_new(8);
pub(crate) struct Gate {
    _slot: SemaphorePermit<'static>,
    _meter: Option<OwnedMutexGuard<()>>,
}
pub(crate) async fn gate() -> Result<Option<Gate>> {
    let Ok(batch) = ACTIVE.try_with(Arc::clone) else {
        return Ok(None);
    };
    let meter = if batch.tokens.is_some() || batch.usd.is_some() {
        Some(batch.gate.clone().lock_owned().await)
    } else {
        None
    };
    Ok(Some(Gate {
        _slot: INFERENCE.acquire().await?,
        _meter: meter,
    }))
}

pub(crate) fn reserve(model: Option<&str>) -> Result<()> {
    ACTIVE.try_with(|b| b.reserve(model)).unwrap_or(Ok(()))
}
pub(crate) fn record(counts: Counts) -> Result<()> {
    ACTIVE.try_with(|b| b.record(counts)).unwrap_or(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_requests_share_the_master_limit_and_restart_ledger() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("queue.sqlite");
        let db = open(&file)?;
        let b = Arc::new(Budget {
            file: file.clone(),
            group: "one".into(),
            requests: Some(3),
            ..Default::default()
        });
        let mut workers = tokio::task::JoinSet::new();
        for _ in 0..12 {
            workers.spawn(ACTIVE.scope(b.clone(), async {
                if crate::journal::reserve(Some("local:ollama")).is_err() {
                    return false;
                }
                let data = json!({"usage":{"input_tokens":9,"output_tokens":3}});
                crate::usage::report(&data, Some("local:ollama"), None).unwrap();
                true
            }));
        }
        let mut accepted = 0;
        while let Some(done) = workers.join_next().await {
            accepted += usize::from(done?);
        }
        assert_eq!(accepted, 3);
        let snap = view(&db, "one")?;
        assert_eq!(snap["attempts"], 3);
        assert_eq!(snap["reported"]["tokens"], 36);
        assert_eq!(snap["sources"]["local"]["tokens"], 36);
        assert_eq!(view(&db, "two")?["attempts"], 0);
        let restarted = Budget {
            file,
            group: "one".into(),
            tokens: Some(36),
            ..Default::default()
        };
        assert!(restarted.reserve(Some("local:ollama")).is_err());
        Ok(())
    }
}
