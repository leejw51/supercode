use crate::{
    event_capnp::event,
    files,
    library::{self, Library},
};
use anyhow::{Context, Result, ensure};
use capnp::{message, serialize_packed};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{io::Write, path::PathBuf, time::SystemTime};

pub struct Session {
    pub library: Library,
    path: Option<PathBuf>,
    pub id: i64,
    pub batch: Option<String>,
    pub items: Vec<Value>,
    pub server: crate::pty::Server,
}

fn unpack(data: &[u8]) -> Result<(u64, Value)> {
    let msg = serialize_packed::read_message(data, Default::default())?;
    let e = msg.get_root::<event::Reader>()?;
    Ok((
        e.get_unix_time(),
        serde_json::from_str(e.get_item()?.to_str()?)?,
    ))
}

fn pack(time: u64, item: &Value) -> Result<Vec<u8>> {
    let mut msg = message::Builder::new_default();
    let mut e = msg.init_root::<event::Builder>();
    e.set_unix_time(time);
    e.set_item(item.to_string().as_str());
    let mut bytes = vec![];
    serialize_packed::write_message(&mut bytes, &msg)?;
    Ok(bytes)
}
pub fn migrate(tx: &rusqlite::Transaction, migrations: &[&str]) -> Result<usize> {
    let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(
        version as usize <= migrations.len(),
        "database requires a newer supercode"
    );
    for sql in &migrations[version as usize..] {
        tx.execute_batch(sql)?;
    }
    if version as usize != migrations.len() {
        tx.pragma_update(None, "user_version", migrations.len() as u32)?;
    }
    Ok(version as usize)
}
impl Library {
    pub fn open(dir: &std::path::Path, cwd: &str) -> Result<Self> {
        crate::platform::private_dir(dir)?;
        let mut db = Connection::open(dir.join("history.db"))?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let migrations = [
            "CREATE TABLE sessions(id INTEGER PRIMARY KEY, cwd TEXT NOT NULL);
            CREATE TABLE events(session INTEGER NOT NULL REFERENCES sessions, data BLOB NOT NULL);
            CREATE INDEX by_session ON events(session);",
            "CREATE TABLE notes(cwd TEXT NOT NULL, name TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY(cwd,name));",
            include_str!("library.sql"),
            include_str!("tags.sql"),
            include_str!("files.sql"),
            "CREATE TABLE IF NOT EXISTS agent_progress(
                id INTEGER PRIMARY KEY, session INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                cwd TEXT NOT NULL, goal INTEGER NOT NULL, created INTEGER NOT NULL DEFAULT (unixepoch()),
                kind TEXT NOT NULL, detail TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS progress_engine ON agent_progress(id) WHERE kind='engine';
             CREATE INDEX IF NOT EXISTS progress_session ON agent_progress(session,cwd,id);",
            "CREATE TABLE IF NOT EXISTS edit_hooks(
                session INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                cwd TEXT NOT NULL, stage TEXT NOT NULL CHECK(stage IN ('before','after')),
                command TEXT NOT NULL, PRIMARY KEY(session,cwd,stage));",
        ];
        let old = migrate(&tx, &migrations)?;
        if old < 5 {
            files::migrate(&tx)?;
            let mut query = tx.prepare("SELECT rowid,data FROM events")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let (time, mut item) = unpack(row.get_ref(1)?.as_blob()?)?;
                if files::images(&tx, &mut item, false)? {
                    tx.execute(
                        "UPDATE events SET data=? WHERE rowid=?",
                        (pack(time, &item)?, row.get::<_, i64>(0)?),
                    )?;
                }
            }
        }
        {
            let mut query=tx.prepare("SELECT s.cwd,e.session,e.data FROM pending_events pending JOIN events e ON pending.event_id=e.rowid JOIN sessions s ON e.session=s.id ORDER BY pending.event_id")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let (time, mut item) = unpack(row.get_ref(2)?.as_blob()?)?;
                files::images(&tx, &mut item, true)?;
                library::index(&tx, row.get_ref(0)?.as_str()?, row.get(1)?, time, &item)?;
            }
        }
        tx.execute("DELETE FROM pending_events", [])?;
        tx.commit()?;
        Ok(Self {
            db,
            cwd: cwd.into(),
        })
    }
}

pub(crate) fn remove_events(
    tx: &rusqlite::Transaction,
    id: i64,
    items: &[Value],
    selected: impl Fn(usize, &Value) -> bool,
) -> Result<()> {
    let events = tx
        .prepare("SELECT rowid FROM events WHERE session=? ORDER BY rowid")?
        .query_map([id], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        events.len() == items.len(),
        "History changed. Reload first."
    );
    // Match the order of library::index, retaining IDs and tags on untouched records.
    let mut records: std::collections::HashMap<String, std::collections::VecDeque<i64>> =
        Default::default();
    {
        let mut query = tx.prepare("SELECT kind,id FROM records WHERE session=? ORDER BY id")?;
        let mut rows = query.query([id])?;
        while let Some(r) = rows.next()? {
            records.entry(r.get(0)?).or_default().push_back(r.get(1)?);
        }
    }
    let mut first = items.len();
    for (i, item) in items.iter().enumerate() {
        let remove = selected(i, item) || (item["type"] == "checkpoint" && i >= first);
        let mut record = |kind: &str| -> Result<()> {
            let id = records
                .get_mut(kind)
                .and_then(|q| q.pop_front())
                .context("History index changed. Reload first.")?;
            if remove {
                tx.execute("DELETE FROM records WHERE id=?", [id])?;
            }
            Ok(())
        };
        if item["role"] == "user" {
            record("prompt")?;
            if let Some(parts) = item["content"].as_array() {
                for _ in parts.iter().filter(|v| {
                    v["image_url"]
                        .as_str()
                        .is_some_and(|url| url.contains(";base64,"))
                }) {
                    record("image")?;
                }
            }
        } else {
            match item["type"].as_str() {
                Some("function_call") if item["name"] == "ask_user" => record("question")?,
                Some("function_call") => record("command")?,
                Some("function_call_output") => record("output")?,
                Some("message") => record("answer")?,
                _ => {}
            }
        }
        if remove {
            first = first.min(i);
            tx.execute("DELETE FROM events WHERE rowid=?", [events[i]])?;
        }
    }
    if first == items.len() {
        return Ok(());
    }
    // Recovery uses event offsets. Preserve metering but retire affected goals.
    let goal = items[..=first]
        .iter()
        .rposition(|r| r["role"] == "user")
        .unwrap_or(0) as i64;
    tx.execute(
        "DELETE FROM agent_progress WHERE session=? AND goal>=? AND kind!='usage'",
        (id, goal),
    )?;
    tx.execute(
        "UPDATE agent_progress SET goal=-id WHERE session=? AND goal>=? AND kind='usage'",
        (id, goal),
    )?;
    Ok(())
}

pub(crate) fn packed_items(tx: &rusqlite::Transaction, id: i64) -> Result<Vec<Value>> {
    let mut query = tx.prepare("SELECT data FROM events WHERE session=? ORDER BY rowid")?;
    let mut rows = query.query([id])?;
    let mut items = Vec::new();
    while let Some(r) = rows.next()? {
        items.push(unpack(r.get_ref(0)?.as_blob()?)?.1);
    }
    Ok(items)
}

impl Session {
    pub fn by_id(dir: PathBuf, cwd: &str, id: i64) -> Result<Self> {
        let library = Library::open(&dir, cwd)?;
        ensure!(
            library.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE cwd=? AND id=?)",
                (cwd, id),
                |r| r.get::<_, bool>(0)
            )?,
            "unknown project session"
        );
        Ok(Self {
            library,
            path: Some(dir.join(format!("{id}.jsonl"))),
            id,
            batch: None,
            items: vec![],
            server: Default::default(),
        })
    }
    pub fn bind_transcript(&mut self, dir: &std::path::Path, p: crate::Provider) -> Result<()> {
        self.path = Some(dir.join(format!("{}-{}.jsonl", p.name(), self.id)));
        self.export()
    }

    pub fn open(dir: PathBuf, cwd: &str, resume: bool) -> Result<Self> {
        Self::open_with_transcript(dir, cwd, resume, true)
    }

    pub(crate) fn open_with_transcript(
        dir: PathBuf,
        cwd: &str,
        resume: bool,
        export: bool,
    ) -> Result<Self> {
        let library = Library::open(&dir, cwd)?;
        let tx = &library.db;
        let id = if resume {
            tx.query_row("SELECT id FROM sessions WHERE cwd=? AND EXISTS (SELECT 1 FROM events WHERE session=sessions.id) ORDER BY id DESC LIMIT 1", [cwd], |r| r.get(0)).context("no saved session in this directory")?
        } else {
            tx.execute("INSERT INTO sessions(cwd) VALUES (?)", [cwd])?;
            tx.last_insert_rowid()
        };
        let mut s = Self {
            library,
            path: export.then(|| dir.join(format!("{id}.jsonl"))),
            id,
            batch: None,
            items: vec![],
            server: Default::default(),
        };
        if resume {
            s.export()?;
        }
        Ok(s)
    }

    pub fn save(&mut self, start: usize) -> Result<()> {
        let mut lines = Vec::new();
        // Indexing an event can read before writing. Reserve the writer now
        // so concurrent SSH sessions wait instead of upgrading read locks.
        let tx = self
            .library
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for item in &self.items[start..] {
            let time = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_secs();
            library::index(&tx, &self.library.cwd, self.id, time, item)?;
            let mut item = item.clone();
            files::images(&tx, &mut item, false)?;
            if self.path.is_some() {
                writeln!(lines, "{}", json!({"time":time,"item":item}))?;
            }
            if let Some(batch) = &self.batch {
                item["_sc_batch"] = json!(batch);
            }
            let bytes = pack(time, &item)?;
            tx.execute("INSERT INTO events VALUES (?,?)", (self.id, bytes))?;
            tx.execute(
                "DELETE FROM pending_events WHERE event_id=last_insert_rowid()",
                [],
            )?;
        }
        tx.commit()?;
        let Some(path) = &self.path else {
            return Ok(());
        };
        if start > 0 && !path.exists() {
            return self.export();
        }
        crate::platform::append(path)?.write_all(&lines)?;
        Ok(())
    }

    pub fn revision(&self) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        self.items.hash(&mut hash);
        format!("{:016x}", hash.finish())
    }

    // Drop stale summaries and keep every surviving tool exchange paired.
    pub fn revise(&mut self, index: usize, rewind: bool) -> Result<()> {
        let target = self.items.get(index).context("Missing history item")?;
        ensure!(!rewind || target["role"] == "user", "Select a user prompt");
        let tx = self
            .library
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        remove_events(&tx, self.id, &self.items, |i, item| {
            let paired = target["call_id"].is_string()
                && item["call_id"] == target["call_id"]
                && matches!(
                    item["type"].as_str(),
                    Some("function_call" | "function_call_output")
                );
            i == index || (rewind && i >= index) || paired
        })?;
        tx.commit()?;
        self.export()
    }

    pub fn clear_history(&mut self) -> Result<()> {
        let tx = self
            .library
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM pending_events WHERE event_id IN (SELECT rowid FROM events WHERE session=?)", [self.id])?;
        for sql in [
            "DELETE FROM events WHERE session=?",
            "DELETE FROM records WHERE session=?",
            "DELETE FROM agent_progress WHERE session=?",
            "DELETE FROM edit_hooks WHERE session=?",
        ] {
            tx.execute(sql, [self.id])?;
        }
        // Replace the transcript rather than following a link or touching shared files.
        if let Some(path) = &self.path {
            tempfile::NamedTempFile::new_in(
                path.parent().context("missing transcript directory")?,
            )?
            .persist(path)?;
        }
        tx.commit()?;
        self.items.clear();
        Ok(())
    }

    fn export(&mut self) -> Result<()> {
        let mut file = self
            .path
            .as_ref()
            .map(|path| tempfile::NamedTempFile::new_in(path.parent().unwrap()))
            .transpose()?;
        let mut query = self
            .library
            .db
            .prepare("SELECT data FROM events WHERE session=? ORDER BY rowid")?;
        let mut rows = query.query([self.id])?;
        self.items.clear();
        while let Some(row) = rows.next()? {
            let (time, mut item) = unpack(row.get_ref(0)?.as_blob()?)?;
            if let Some(file) = &mut file {
                writeln!(file, "{}", json!({"time":time,"item":item}))?;
            }
            if let Some(fields) = item.as_object_mut() {
                fields.remove("_sc_batch");
            }
            files::images(&self.library.db, &mut item, true)?;
            self.items.push(item);
        }
        if let (Some(file), Some(path)) = (file, &self.path) {
            file.persist(path)?;
        }
        Ok(())
    }
}

impl Library {
    pub fn notes(&self) -> Result<std::collections::BTreeMap<String, String>> {
        let mut q = self.db.prepare("SELECT name,body FROM notes WHERE cwd=?")?;
        Ok(q.query_map([&self.cwd], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn note_tags(&self) -> Result<std::collections::BTreeMap<String, String>> {
        let mut q = self
            .db
            .prepare("SELECT title,tags FROM records WHERE cwd=? AND kind='note'")?;
        Ok(q.query_map([&self.cwd], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn save_note(&self, name: &str, body: &str, tags: Option<&str>) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.note(name, Some(body))?;
        if let Some(tags) = tags {
            let id = tx.query_row(
                "SELECT id FROM records WHERE cwd=? AND kind='note' AND title=?",
                (&self.cwd, name),
                |row| row.get(0),
            )?;
            self.tag(id, tags)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn note(&self, name: &str, body: Option<&str>) -> Result<()> {
        ensure!(
            !name.trim().is_empty() && name.len() <= 256,
            "invalid note name"
        );
        if let Some(text) = body {
            self.db.execute(
                "INSERT INTO notes(name,body,cwd) VALUES(?,?,?) ON CONFLICT(cwd,name) DO UPDATE SET body=excluded.body",
                (name,text,&self.cwd),
            )?;
        } else {
            self.db.execute(
                "DELETE FROM notes WHERE name=? AND cwd=?",
                (name, &self.cwd),
            )?;
        }
        Ok(())
    }
    pub fn memory(&self, args: &[String]) -> Result<()> {
        match args {
            [] => println!("{}", serde_json::to_string_pretty(&self.notes()?)?),
            [key] => println!("{}", self.notes()?.get(key).context("unknown note")?),
            [key, body] => self.note(key, Some(body))?,
            _ => anyhow::bail!("usage: --memory [NAME [TEXT]]"),
        }
        Ok(())
    }
}
