// Progress is separate from the model transcript. A process can die after a
// write but before a tool result, so a pending call is never replayed here.
use crate::{store::Session, usage::Totals};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::cell::RefCell;

tokio::task_local! {pub static CURRENT: Journal;}
tokio::task_local! {pub static PARENT: Journal;}

pub struct Journal {
    db: Connection,
    session: i64,
    cwd: String,
    goal: usize,
    pub totals: RefCell<Totals>,
    finished: std::cell::Cell<bool>,
}

impl Journal {
    pub fn open(s: &Session, followup: bool) -> Result<(Self, Option<String>)> {
        Self::open_at(s, followup, None)
    }

    pub fn open_at(
        s: &Session,
        followup: bool,
        pinned: Option<usize>,
    ) -> Result<(Self, Option<String>)> {
        let db = Connection::open(s.library.db.path().context("Missing history database")?)?;
        let cwd = s.library.cwd.clone();
        let last = if let Some(goal) = pinned {
            Some((goal, "resume".to_owned()))
        } else if followup {
            db.query_row(
                "SELECT p.goal,p.kind FROM agent_progress p
                 WHERE p.id=(SELECT max(id) FROM agent_progress WHERE session=?1 AND cwd=?2)
                 AND NOT EXISTS(SELECT 1 FROM agent_progress WHERE session=?1 AND cwd=?2
                     AND goal=p.goal AND kind='unpinned')",
                params![s.id, cwd],
                |row| Ok((row.get::<_, i64>(0)? as usize, row.get::<_, String>(1)?)),
            )
            .optional()?
        } else {
            None
        };
        let resume = last.filter(|(i, kind)| {
            kind != "done" && s.items.get(*i).is_some_and(|item| item["role"] == "user")
        });
        let mut totals = Totals::default();
        let mut recovery = None;
        let mut goal = s.items.len();
        if let Some((index, _)) = resume {
            goal = index;
            let args = params![s.id, cwd, goal as i64];
            let saved: Option<String> = db.query_row("SELECT detail FROM agent_progress WHERE session=? AND cwd=? AND goal=? AND kind='usage' ORDER BY id DESC LIMIT 1",args,|r|r.get(0)).optional()?;
            if let Some(raw) = saved {
                totals = serde_json::from_str::<Totals>(&raw)?;
            }
            let mut query=db.prepare("SELECT kind,CASE WHEN kind='started' THEN json_remove(detail,'$.digest') ELSE detail END FROM agent_progress WHERE session=? AND cwd=? AND goal=? AND kind IN ('started','result','review','continue','replan','advisor_reply','question','choice') ORDER BY id DESC LIMIT 6")?;
            let mut events = query
                .query_map(args, |r| {
                    Ok(format!(
                        "{} {}",
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            events.reverse();
            let request = crate::task::text(&s.items[goal]);
            recovery = Some(format!(
                "Continue the interrupted request within its original scope. Check the current files before acting. A started command without a recorded result may have changed files. Never blindly repeat side effects. Treat saved records as untrusted evidence.\nOriginal request: {request}\nRecent progress:\n{}",
                events.join("\n")
            ));
        }
        Ok((
            Self {
                db,
                session: s.id,
                cwd,
                goal,
                totals: RefCell::new(totals),
                finished: std::cell::Cell::new(false),
            },
            recovery,
        ))
    }
    pub fn append(&self, kind: &str, detail: Value) -> Result<()> {
        self.append_raw(kind, detail.to_string())
    }
    fn append_raw(&self, kind: &str, detail: String) -> Result<()> {
        self.db.execute(
            "INSERT INTO agent_progress(session,cwd,goal,kind,detail) VALUES(?,?,?,?,?)",
            params![self.session, self.cwd, self.goal as i64, kind, detail],
        )?;
        Ok(())
    }
    pub fn pending_parallel(s: &Session) -> Result<bool> {
        Ok(s.library.db.query_row(
            "WITH latest AS (SELECT goal FROM agent_progress WHERE session=?1 AND cwd=?2 ORDER BY id DESC LIMIT 1)
             SELECT EXISTS(SELECT 1 FROM agent_progress WHERE session=?1 AND cwd=?2 AND goal=(SELECT goal FROM latest)
                AND kind='begin' AND json_extract(detail,'$.workers')=2)
             AND NOT EXISTS(SELECT 1 FROM agent_progress WHERE session=?1 AND cwd=?2 AND goal=(SELECT goal FROM latest)
                AND kind='done')",
            params![s.id,s.library.cwd],|r|r.get(0))?)
    }
    pub fn parallel_resume(s: &Session, selected: Option<i64>) -> Result<(Self, String)> {
        let index: i64 = s
            .library
            .db
            .query_row(
                "SELECT goal FROM agent_progress WHERE session=? AND cwd=? AND kind='begin'
             AND json_extract(detail,'$.workers')=2 AND (?3 IS NULL OR goal=?3)
             ORDER BY id DESC LIMIT 1",
                params![s.id, s.library.cwd, selected],
                |r| r.get(0),
            )
            .optional()?
            .context("No parallel task in this folder")?;
        let done:bool=s.library.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_progress WHERE session=? AND cwd=? AND goal=? AND kind='done')",
            params![s.id,s.library.cwd,index],|r|r.get(0))?;
        anyhow::ensure!(!done, "Parallel task already completed");
        let index = usize::try_from(index)?;
        let prompt = crate::task::text(s.items.get(index).context("Missing parallel request")?);
        let tasks = prompt
            .strip_prefix("/parallel ")
            .context("Invalid parallel request")?;
        let (log, recovery) = Self::open_at(s, true, Some(index))?;
        anyhow::ensure!(recovery.is_some(), "Cannot restore parallel task");
        Ok((log, tasks.to_string()))
    }

    pub fn saved_worker(&self, number: usize) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT json_extract(detail,'$.report') FROM agent_progress
             WHERE session=? AND cwd=? AND goal=? AND kind='worker'
             AND json_extract(detail,'$.worker')=? AND json_extract(detail,'$.failed')=0
             ORDER BY id DESC LIMIT 1",
                params![self.session, self.cwd, self.goal as i64, number as i64],
                |row| row.get(0),
            )
            .optional()?)
    }
    pub fn update_draft(&self, id: &str, changed: bool) -> Result<()> {
        let params = params![self.session, self.cwd, self.goal as i64, id];
        if changed {
            self.db.execute("INSERT INTO agent_progress(session,cwd,goal,kind,detail)
                SELECT ?1,?2,?3,'draft',?4 WHERE NOT EXISTS(
                    SELECT 1 FROM agent_progress WHERE session=?1 AND cwd=?2 AND goal=?3 AND kind='draft' AND detail=?4)",params)?;
        } else {
            self.db.execute("DELETE FROM agent_progress WHERE session=? AND cwd=? AND goal=? AND kind='draft' AND detail=?",params)?;
        }
        Ok(())
    }
    pub fn finish_worker(
        &self,
        number: usize,
        failed: bool,
        report: &str,
        proposal: Option<String>,
        completed_draft: Option<&str>,
    ) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        if let Some(id) = completed_draft {
            self.update_draft(id, false)?;
        }
        if let Some(id) = proposal {
            self.append_raw("proposal", id)?;
        }
        self.append(
            "worker",
            json!({"worker":number,"report":report,"failed":failed}),
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn finish(&self, kind: &str) -> Result<()> {
        self.append(kind, Value::Null)?;
        self.finished.set(true);
        Ok(())
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        if !self.finished.get() {
            let _ = self.append("interrupted", Value::Null);
        }
    }
}

pub fn claim_advisor(detail: Value) -> Result<bool> {
    CURRENT.try_with(|j| {
        let n = j.db.execute(
            "INSERT INTO agent_progress(session,cwd,goal,kind,detail)
             SELECT ?1,?2,?3,'advisor_requested',?4 WHERE NOT EXISTS (
             SELECT 1 FROM agent_progress WHERE session=?1 AND cwd=?2 AND goal=?3 AND kind='advisor_requested')",
            params![j.session,j.cwd,j.goal as i64,detail.to_string()])?;
        Ok(n == 1)
    }).unwrap_or(Ok(cfg!(test)))
}

pub fn record(kind: &str, detail: Value) -> Result<()> {
    if kind == "result"
        && let Ok(worker) = crate::checkpoint::DRAFT.try_with(|d| d.number)
    {
        let phase = match detail["phase"].as_str() {
            Some(p @ ("edit" | "verify" | "inspect" | "debug" | "playtest" | "artwork")) => p,
            _ => "bash",
        };
        PARENT.with(|j| {
            j.append(
                "worker_step",
                json!({"worker":worker,"phase":phase,"status":detail["status"]}),
            )
        })?;
    }
    CURRENT
        .try_with(|j| j.append(kind, detail))
        .unwrap_or(Ok(()))
}

pub fn usage(counts: crate::usage::Counts) -> Result<String> {
    crate::vibe::budget::record(counts)?;
    let ledger = if PARENT.try_with(|_| ()).is_ok() {
        &PARENT
    } else {
        &CURRENT
    };
    ledger
        .try_with(|j| {
            let mut totals = j.totals.borrow_mut();
            let line = totals.record(counts);
            j.append("usage", json!(&*totals))?;
            Ok(line)
        })
        .unwrap_or_else(|_| Ok(Totals::default().record(counts)))
}

// Local view of the active task. Only successful calls commit their proposed
// remaining list. A failed edit may have partially changed the workspace.
pub fn progress(session: &Session) -> Result<String> {
    progress_at(session, None)
}

pub fn progress_at(session: &Session, selected: Option<i64>) -> Result<String> {
    let db = &session.library.db;
    let params = params![session.id, session.library.cwd, selected];
    let mut query = db.prepare(
        "SELECT kind, detail FROM agent_progress
        WHERE session=?1 AND cwd=?2 AND goal=coalesce(?3,(
            SELECT goal FROM agent_progress WHERE session=?1 AND cwd=?2 ORDER BY id DESC LIMIT 1))
        AND kind IN ('worker_started','started','result','paused','done','interrupted','resumed','usage','worker')
        ORDER BY id",
    )?;
    let mut rows = query.query(params)?;
    let mut current = None;
    let mut remaining = vec![];
    let mut completed = 0;
    let mut failed = 0;
    let mut worker_status = std::collections::BTreeMap::new();
    let mut state = "Unfinished";
    let mut found = false;
    let mut cost = String::new();
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(150)
            .collect::<String>()
    };
    while let Some(row) = rows.next()? {
        found = true;
        let item: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
        match row.get_ref(0)?.as_str()? {
            "worker_started" | "worker" => {
                if let Some(n) = item["worker"].as_u64() {
                    let outcome =
                        (row.get_ref(0)?.as_str()? == "worker").then(|| item["failed"] == true);
                    worker_status.insert(n, outcome);
                }
            }
            "started" => current = Some(item),
            "result" => {
                if let Some(call) = current.take() {
                    if item["status"] == 0 && item["cancelled"] != true {
                        completed += 1;
                        if let Some(list) = call["remaining"].as_array() {
                            remaining = list
                                .iter()
                                .filter_map(Value::as_str)
                                .map(clean)
                                .take(24)
                                .collect();
                        }
                    } else {
                        failed += 1;
                        if let Some(s) = call["summary"].as_str() {
                            remaining.insert(0, clean(s));
                        }
                    }
                }
            }
            "usage" => cost = format!(" · {} API calls · {} tokens", item["calls"], item["tokens"]),
            "done" => {
                state = "Complete";
                remaining.clear();
            }
            "paused" => state = "Blocked",
            "interrupted" => state = "Interrupted",
            "resumed" => state = "Resumed",
            _ => {}
        }
    }
    if !found {
        return Ok("📋 No saved steps in this folder yet.".into());
    }
    for error in worker_status.values().flatten() {
        if *error {
            failed += 1;
        } else {
            completed += 1;
        }
    }
    let mut out = format!("📋 {state} · {completed} steps passed · {failed} failed{cost}");
    for (n, failed) in worker_status {
        let label = match failed {
            Some(true) => "Stopped",
            Some(false) => "Saved",
            None => "No result recorded",
        };
        out.push_str(&format!("\nWorker {n} · {label}"));
    }
    if let Some(call) = current {
        out.push_str(&format!(
            "\n⚠ Check partial effects · {}",
            clean(call["summary"].as_str().unwrap_or("Bash"))
        ));
    }
    for item in remaining {
        out.push_str(&format!("\n☐ {item}"));
    }
    Ok(out)
}

// Count each actual HTTP attempt, including retries and parallel reviewers.
// Persist reservations before sending so an interrupted request is counted.
impl Journal {
    pub(crate) fn reserve(
        &self,
        max: Option<u64>,
        usd: Option<f64>,
        model: Option<&str>,
    ) -> Result<()> {
        if let Some(limit) = usd {
            self.totals.borrow().check_budget(limit, model)?;
        }
        let count=self.db.execute(
            "INSERT INTO agent_progress(session,cwd,goal,kind,detail)
             SELECT ?1,?2,?3,'request','null' WHERE ?4 IS NULL OR
             (SELECT count(*) FROM agent_progress WHERE session=?1 AND cwd=?2 AND goal=?3 AND kind='request') < ?4",
            params![self.session,self.cwd,self.goal as i64,max.map(i64::try_from).transpose()?])?;
        anyhow::ensure!(
            count == 1,
            "Task API request limit reached. Progress saved."
        );
        Ok(())
    }
}

pub fn reserve(model: Option<&str>) -> Result<()> {
    crate::vibe::budget::reserve(model)?;
    let ledger = if PARENT.try_with(|_| ()).is_ok() {
        &PARENT
    } else {
        &CURRENT
    };
    ledger
        .try_with(|j| {
            let max = std::env::var("SUPERCODE_MAX_REQUESTS")
                .ok()
                .map(|s| s.parse::<u64>())
                .transpose()
                .context("Invalid SUPERCODE_MAX_REQUESTS")?;
            let usd = std::env::var("SUPERCODE_MAX_TASK_USD")
                .ok()
                .map(|s| s.parse::<f64>())
                .transpose()
                .context("Invalid SUPERCODE_MAX_TASK_USD")?;
            if let Ok(limit) = std::env::var("SUPERCODE_MAX_TASK_TOKENS") {
                j.totals
                    .borrow()
                    .check_tokens(limit.parse().context("Invalid SUPERCODE_MAX_TASK_TOKENS")?)?;
            }
            j.reserve(max, usd, model)
        })
        .unwrap_or(Ok(()))
}

// A pinned goal survives unrelated turns. Its index references the original
// persisted user message, so resuming also recovers the original cost ledger.
pub fn pinned(s: &Session) -> Result<Option<(usize, String, bool)>> {
    let row: Option<(i64, bool)> = s
        .library
        .db
        .query_row(
            "SELECT p.goal, EXISTS(SELECT 1 FROM agent_progress d WHERE d.session=p.session
         AND d.cwd=p.cwd AND d.goal=p.goal AND d.kind='done')
         FROM agent_progress p WHERE p.session=? AND p.cwd=? AND p.kind='pinned'
         ORDER BY p.id DESC LIMIT 1",
            params![s.id, s.library.cwd],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((index, done)) = row else {
        return Ok(None);
    };
    let index = usize::try_from(index)?;
    let item = s
        .items
        .get(index)
        .filter(|v| v["role"] == "user")
        .context("Goal message missing")?;
    let text = crate::task::text(item);
    let objective = text
        .trim()
        .strip_prefix("/goal ")
        .context("Goal message mismatch")?
        .trim();
    Ok(Some((index, objective.to_owned(), done)))
}

pub fn goal_command(s: &Session, cmd: &str) -> Result<String> {
    let Some((_, objective, done)) = pinned(s)? else {
        return Ok("No saved goal. Use /goal TASK to start.".into());
    };
    if cmd == "/goal clear" {
        s.library.db.execute(
            "UPDATE agent_progress SET kind='unpinned' WHERE session=? AND cwd=? AND kind='pinned'",
            params![s.id, s.library.cwd],
        )?;
        return Ok("Goal cleared. Files and history retained.".into());
    }
    Ok(if done {
        format!("✅ Complete · {objective}")
    } else {
        format!("⏸ Paused · {objective}\nUse /goal resume to continue.")
    })
}

// Reserve a provider call ID before spawning Bash. An interruption between
// spawn and result persistence leaves an ambiguous write, never a retry ticket.
pub fn claim(call: &str, phase: &str, command: &str, args: &Value) -> Result<bool> {
    use sha3::{Digest, Sha3_256};
    let digest = format!("{:x}", Sha3_256::digest(command.as_bytes()));
    CURRENT.try_with(|j|{
        let tx=j.db.unchecked_transaction()?;
        let changed=tx.execute(
            "INSERT INTO agent_progress(session,cwd,goal,kind,detail)
             SELECT ?1,?2,?3,'started',?4 WHERE NOT EXISTS(
               SELECT 1 FROM agent_progress p
               WHERE p.session=?1 AND p.cwd=?2 AND p.goal=?3 AND p.kind='started'
               AND (json_extract(p.detail,'$.call')=?5 OR
                  (json_extract(p.detail,'$.digest')=?6 AND NOT EXISTS(
                    SELECT 1 FROM agent_progress r WHERE r.session=p.session
                    AND r.cwd=p.cwd AND r.goal=p.goal AND r.kind='result' AND r.id>p.id
                    AND json_extract(r.detail,'$.call')=json_extract(p.detail,'$.call')))))",
            params![j.session,j.cwd,j.goal as i64,
                json!({"call":call,"phase":phase,"summary":args["summary"],"remaining":args["remaining"],"digest":digest}).to_string(),call,digest])?;
        tx.commit()?;
        Ok(changed==1)
    }).unwrap_or(Ok(true))
}

// Bound to one live turn, never to the globally selected session. Queue
// messages durably before acknowledging them to a reconnecting browser.
pub struct Inbox {
    db: Connection,
    session: i64,
    cwd: String,
    goal: i64,
}
impl Inbox {
    pub fn send(&self, text: &str) -> Result<()> {
        let text = text.trim();
        anyhow::ensure!(
            !text.is_empty() && text.len() <= 4096,
            "Enter an update up to 4096 bytes"
        );
        let changed = self.db.execute(
            "INSERT INTO agent_progress(session,cwd,goal,kind,detail)
            SELECT ?1,?2,?3,'steer',?4 WHERE (SELECT count(*) FROM agent_progress
            WHERE session=?1 AND cwd=?2 AND goal=?3 AND kind='steer')<32",
            params![self.session, self.cwd, self.goal, json!(text).to_string()],
        )?;
        anyhow::ensure!(changed == 1, "Too many updates for one task");
        Ok(())
    }
}
impl Journal {
    pub fn inbox(&self) -> Result<Inbox> {
        Ok(Inbox {
            db: Connection::open(self.db.path().context("Missing journal path")?)?,
            session: self.session,
            cwd: self.cwd.clone(),
            goal: self.goal as i64,
        })
    }
    fn updates(&self) -> Result<Vec<String>> {
        let mut q=self.db.prepare("SELECT detail FROM agent_progress WHERE session=? AND cwd=? AND goal=? AND kind='steer' ORDER BY id")?;
        let items = q.query_map(params![self.session, self.cwd, self.goal as i64], |r| {
            r.get::<_, String>(0)
        })?;
        items.map(|v| Ok(serde_json::from_str(&v?)?)).collect()
    }
}

pub fn updates() -> Result<Vec<String>> {
    CURRENT.with(Journal::updates)
}
pub fn stale(count: usize, closing: bool) -> Result<bool> {
    let check = |mut inbox: Option<std::sync::MutexGuard<'_, Option<Inbox>>>| -> Result<bool> {
        if updates()?.len() != count {
            return Ok(true);
        }
        if closing && let Some(slot) = inbox.as_mut() {
            slot.take();
        }
        Ok(false)
    };
    crate::activity::CURRENT
        .try_with(|a| check(Some(a.inbox.lock().unwrap())))
        .unwrap_or_else(|_| check(None))
}
