// Only verified addresses are used to choose a directory. Never accept a path from the client.
use crate::{Provider, remote::Agent, store::Session};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, fs, io::Write, path::PathBuf, sync::Arc};
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct Workspace {
    pub address: String,
    pub(crate) dir: PathBuf,
}
fn session_id() -> String {
    uuid::Builder::from_random_bytes(rand::random())
        .into_uuid()
        .simple()
        .to_string()
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct GridView {
    order: Vec<String>,
    group: Option<Vec<String>>,
    selected: Option<String>,
    focused: Option<String>,
    camera: Option<[f64; 5]>,
    positions: HashMap<String, [f64; 2]>,
    vertical: bool,
}

impl Workspace {
    fn terminal_db(&self) -> Result<rusqlite::Connection> {
        let dir = self.dir.join("vibeshell");
        crate::platform::private_dir(&dir)?;
        let mut db = crate::scrollback::open(&dir.join("queue.sqlite"))?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM ssh_view)", [], |r| {
            r.get::<_, bool>(0)
        })? {
            let legacy = self.read("view.jsonl")?;
            let page = if legacy.first().is_some_and(|v| v["ssh"] == true) {
                "shell"
            } else {
                ""
            };
            tx.execute("INSERT INTO ssh_view VALUES(1,?1,'{}')", [page])?;
            Self::store_tabs(&tx, &self.read("ssh-tabs.jsonl")?)?;
        }
        tx.commit()?;
        Ok(db)
    }
    fn store_tabs(db: &rusqlite::Connection, rows: &[Value]) -> Result<()> {
        db.execute("DELETE FROM ssh_terminals", [])?;
        for (i, r) in rows.iter().enumerate() {
            let mut config = r.clone();
            let cwd = config
                .as_object_mut()
                .context("invalid tab")?
                .remove("cwd")
                .and_then(|v| v.as_str().map(str::to_owned));
            db.execute(
                "INSERT INTO ssh_terminals VALUES(?1,?2,?3,?4)",
                rusqlite::params![
                    r["id"].as_str().context("missing id")?,
                    i as i64,
                    config.to_string(),
                    cwd
                ],
            )?;
        }
        Ok(())
    }
    fn load_tabs(db: &rusqlite::Connection) -> Result<Vec<Value>> {
        let mut stmt = db.prepare("SELECT config,cwd FROM ssh_terminals ORDER BY position")?;
        let mut rows = stmt.query([])?;
        let mut result = vec![];
        while let Some(row) = rows.next()? {
            let mut config: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
            if let Some(path) = row.get::<_, Option<String>>(1)? {
                config["cwd"] = json!(path);
            }
            result.push(config)
        }
        Ok(result)
    }
    pub fn set_ssh_folder(&self, id: &str, cwd: &str) -> Result<()> {
        ensure!(
            cwd.starts_with('/') && cwd.len() <= 4096 && !cwd.chars().any(char::is_control),
            "invalid remote folder"
        );
        ensure!(
            self.terminal_db()?
                .execute("UPDATE ssh_terminals SET cwd=?1 WHERE id=?2", [cwd, id])?
                == 1,
            "unknown tab"
        );
        Ok(())
    }
    fn save_view(&self, v: &Value) -> Result<Value> {
        let mut connection = self.terminal_db()?;
        let db = connection.transaction()?;
        if let Some(open) = v["open"].as_bool() {
            let page = if !open {
                ""
            } else if v["vibe"] == true {
                "vibeShell"
            } else {
                "shell"
            };
            db.execute("UPDATE ssh_view SET page=?1", [page])?;
        }
        if !v["layout"].is_null() {
            let state: GridView = serde_json::from_value(v["layout"].clone())?;
            let valid = |id: &String| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
            ensure!(
                state.order.len() <= 64
                    && state.order.iter().all(valid)
                    && state
                        .order
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == state.order.len()
                    && state.positions.len() <= 65
                    && state.positions.iter().all(|(id, xy)| {
                        (id == "master" || (valid(id) && state.order.contains(id)))
                            && xy.iter().all(|v| v.abs() <= 30000.)
                    })
                    && state
                        .group
                        .as_ref()
                        .is_none_or(|g| matches!(g.len(), 4 | 9) && g.iter().all(valid))
                    && state.selected.as_ref().is_none_or(valid)
                    && state.focused.as_ref().is_none_or(valid),
                "invalid session layout"
            );
            if let Some([w, h, z, x, y]) = state.camera {
                ensure!(
                    w > 0.
                        && h > 0.
                        && w <= 3000.
                        && h <= 20000.
                        && (0.001..=5.).contains(&z)
                        && x.abs() < 100000.
                        && y.abs() < 100000.,
                    "invalid camera"
                );
            }
            db.execute(
                "UPDATE ssh_view SET layout=?1",
                [serde_json::to_string(&state)?],
            )?;
        }
        db.commit()?;
        Ok(json!({}))
    }

    pub fn new(owner: alloy_primitives::Address) -> Result<Self> {
        Self::open(format!("{owner:#x}"))
    }
    pub fn desktop() -> Result<Self> {
        Self::open("desktop".into())
    }
    fn open(address: String) -> Result<Self> {
        let dir = std::env::home_dir()
            .context("HOME")?
            .join(".supercode/user")
            .join(&address);
        crate::platform::private_dir(&dir)?;
        Ok(Self { address, dir })
    }
    fn read(&self, file: &str) -> Result<Vec<Value>> {
        let path = self.dir.join(file);
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        Ok(fs::read_to_string(path)?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<_>>()?)
    }
    fn edit(
        &self,
        file: &str,
        f: impl FnOnce(&mut Vec<Value>) -> Result<()>,
    ) -> Result<Vec<Value>> {
        if file == "ssh-tabs.jsonl" {
            let mut db = self.terminal_db()?;
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut rows = Self::load_tabs(&tx)?;
            f(&mut rows)?;
            Self::store_tabs(&tx, &rows)?;
            tx.commit()?;
            return Ok(rows);
        }
        let _lock = crate::platform::lock(&self.dir)?;
        let mut rows = self.read(file)?;
        f(&mut rows)?;
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        for row in &rows {
            writeln!(tmp, "{row}")?
        }
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join(file))?;
        Ok(rows)
    }
    pub fn vault(&self, v: &Value) -> Result<Value> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if v["action"] == "vault-list" {
            return Ok(json!({"entries":self.read("vault.jsonl")?}));
        }
        let slot = v["slot"].as_str().context("missing slot")?;
        ensure!(
            slot.len() == 64 && slot.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid vault slot"
        );
        let file = "vault.jsonl";
        if v["action"] == "vault-read" {
            let entry = self.read(file)?.into_iter().find(|r| r["slot"] == slot);
            return Ok(json!({"entry":entry}));
        }
        let mut result = Value::Null;
        self.edit(file,|rows|{
            let old=rows.iter().position(|r|r["slot"]==slot);
            ensure!(old.map(|i|&rows[i]["version"]).unwrap_or(&Value::Null)==&v["version"],"vault changed, reopen SSH");
            if let Some(i)=old{ rows.remove(i); }
            if v["action"]=="vault-write"{
                ensure!(rows.len()<2048,"vault full");
                let field=|key:&str,min:usize,max:usize|->Result<&str>{
                    let value=v[key].as_str().context("invalid vault entry")?;
                    ensure!(value.len()<=max.div_ceil(3)*4 && (min..=max).contains(&STANDARD.decode(value)?.len()),"invalid encrypted field");
                    Ok(value)
                };
                result=json!({"slot":slot,"format":1,"version":session_id(),
                    "wrapped":field("wrapped",40,40)?,"iv":field("iv",12,12)?,"ciphertext":field("ciphertext",17,4112)?});
                rows.push(result.clone());
            }else{ensure!(v["action"]=="vault-delete","invalid request")}
            Ok(())
        })?;
        Ok(json!({"entry":result}))
    }
    pub fn ssh(&self, v: &Value) -> Result<Value> {
        let action = v["action"].as_str().context("action")?;
        if action == "ssh-view" {
            return self.save_view(v);
        }
        if action == "tabs" {
            let db = self.terminal_db()?;
            let (page, layout) = db.query_row("SELECT page,layout FROM ssh_view", [], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            return Ok(
                json!({"rows":Self::load_tabs(&db)?,"restore":!page.is_empty(),"page":page,"layout":serde_json::from_str::<Value>(&layout)?}),
            );
        }
        if action == "tab-folder" {
            self.set_ssh_folder(
                v["id"].as_str().context("id")?,
                v["cwd"].as_str().context("path")?,
            )?;
            return Ok(json!({}));
        }
        if action == "grid-tabs" {
            return self.grid_tabs(v);
        }
        let file = if action.contains("favorite") {
            "ssh-favorites.jsonl"
        } else {
            "ssh-tabs.jsonl"
        };
        let rows = if matches!(action, "favorites" | "tabs") {
            self.read(file)?
        } else {
            self.edit(file,|rows|{
                let id=v["id"].as_str().unwrap_or("");
                if action=="duplicate-tab"{
                    ensure!(rows.len()<64,"connection list full");
                    let source=rows.iter().find(|r|r["id"]==id).context("unknown tab")?;
                    // Only copy connection metadata. Never inherit privilege, credentials or PTY state.
                    let item=json!({"id":session_id(),"host":source["host"],"port":source["port"],"user":source["user"],"label":source["label"]});
                    crate::ssh::command(&item)?;
                    rows.insert(0,item);
                }else if action=="rename-tab"{
                    let label=v["label"].as_str().context("label")?.trim();
                    ensure!(!label.is_empty()&&label.chars().count()<=64&&!label.chars().any(char::is_control),"invalid name");
                    rows.iter_mut().find(|r|r["id"]==id).context("unknown tab")?["label"]=json!(label);
                }else if matches!(action,"unfavorite"|"close-tab"|"select-tab"){
                    let i=rows.iter().position(|r|r["id"]==id).context("unknown connection")?;
                    let row=rows.remove(i);
                    if action=="select-tab"{rows.insert(0,row)}
                }else{
                    ensure!(matches!(action,"favorite"|"open-tab"),"unknown action");
                    crate::ssh::command(v)?;
                    let label=v["label"].as_str().unwrap_or("").trim();
                    ensure!(label.chars().count()<=64&&!label.chars().any(char::is_control),"invalid label");
                    let mut item=json!({"id":session_id(),"host":v["host"],"port":v["port"],"user":v["user"],"label":label});
                    if action=="open-tab" && v["admin"]==true{item["admin"]=json!(true);}
                    if action=="favorite" && let Some(i)=rows.iter().position(|r|r["host"]==v["host"] && r["user"]==v["user"] && r["port"]==v["port"]){
                            item["id"]=rows.remove(i)["id"].clone();
                    }
                    ensure!(rows.len()<if action=="favorite"{256}else{64},"connection list full");
                    rows.insert(0,item)
                }
                Ok(())
            })?
        };
        Ok(json!({"rows":rows}))
    }
    // Reserve the entire grid under one file lock. Reopening or expanding a
    // grid reuses its existing sessions even when the tab order has changed.
    fn grid_tabs(&self, v: &Value) -> Result<Value> {
        let id = v["id"].as_str().context("Choose an SSH session")?;
        let side = v["side"].as_u64().context("Missing grid size")?;
        ensure!(matches!(side, 2 | 3), "Choose 2×2 or 3×3");
        let mut grid = Vec::new();
        self.edit("ssh-tabs.jsonl", |rows| {
            let source = rows
                .iter()
                .find(|r| r["id"] == id && r["admin"] != true)
                .context("Choose a standard SSH session")?
                .clone();
            crate::ssh::command(&source)?;
            grid.push(source.clone());
            for slot in 1..side * side {
                if let Some(row) = rows
                    .iter()
                    .find(|r| r["gridSource"] == id && r["gridSlot"] == slot)
                {
                    grid.push(row.clone());
                    continue;
                }
                ensure!(rows.len() < 64, "Not enough free SSH slots (64 maximum)");
                let row = json!({
                    "id":session_id(),"gridSource":id,"gridSlot":slot,
                    "host":source["host"],"user":source["user"],
                    "port":source["port"],"label":source["label"]
                });
                rows.push(row.clone());
                grid.push(row);
            }
            Ok(())
        })?;
        Ok(json!({"rows":grid}))
    }
    fn session_db(&self) -> Result<rusqlite::Connection> {
        let mut db = rusqlite::Connection::open(self.dir.join("sessions.sqlite"))?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let previous = crate::store::migrate(
            &tx,
            &["CREATE TABLE coding_sessions(
                provider TEXT NOT NULL, cwd TEXT NOT NULL, id INTEGER NOT NULL,
                title TEXT NOT NULL, base TEXT NOT NULL, master INTEGER NOT NULL DEFAULT 0,
                archived INTEGER NOT NULL DEFAULT 0, recent INTEGER NOT NULL,
                PRIMARY KEY(provider,cwd,id));
             CREATE INDEX coding_recent ON coding_sessions(provider,cwd,recent DESC);"],
        )?;
        if previous == 0 {
            // Legacy rows are most recently selected first. Keep the original as a backup.
            for (i, row) in self.read("sessions.jsonl")?.iter().rev().enumerate() {
                let cwd = row["cwd"].as_str().context("missing session workspace")?;
                tx.execute(
                    "INSERT INTO coding_sessions(provider,cwd,id,title,base,master,archived,recent)
                            VALUES(?,?,?,?,?,?,?,?)",
                    rusqlite::params![
                        row["provider"]
                            .as_str()
                            .context("missing session provider")?,
                        cwd,
                        row["id"].as_i64().context("missing session id")?,
                        row["title"].as_str().context("missing session title")?,
                        row["base"].as_str().unwrap_or(cwd),
                        row["master"] == true,
                        row["archived"] == true,
                        i as i64
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(db)
    }
    fn sessions(&self, p: Provider, cwd: &str) -> Result<Vec<Value>> {
        self.session_rows(p, cwd, Some(false))
    }
    fn session_rows(&self, p: Provider, cwd: &str, archived: Option<bool>) -> Result<Vec<Value>> {
        let db = self.session_db()?;
        let mut stmt = db.prepare(
            "SELECT id,title,base,master,archived FROM coding_sessions
            WHERE provider=?1 AND cwd=?2 AND (?3 IS NULL OR archived=?3) ORDER BY recent DESC",
        )?;
        let rows=stmt.query_map((p.name(),cwd,archived),|r|Ok(json!({
            "provider":p.name(),"cwd":cwd,"id":r.get::<_,i64>(0)?,"title":r.get::<_,String>(1)?,
            "base":r.get::<_,String>(2)?,"master":r.get::<_,bool>(3)?,"archived":r.get::<_,bool>(4)?
        })))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    fn select(
        &self,
        p: Provider,
        cwd: &str,
        id: i64,
        title: Option<&str>,
        base: Option<&str>,
    ) -> Result<()> {
        let title = title.map(str::trim);
        if let Some(t) = title {
            ensure!(
                !t.is_empty() && t.chars().count() <= 80 && !t.chars().any(char::is_control),
                "invalid session name"
            );
        }
        let changed=self.session_db()?.execute(
            "INSERT INTO coding_sessions(provider,cwd,id,title,base,recent)
             VALUES(?1,?2,?3,COALESCE(?4,'Session '||?3),COALESCE(?5,?2),
                (SELECT COALESCE(MAX(recent),0)+1 FROM coding_sessions WHERE provider=?1 AND cwd=?2))
             ON CONFLICT(provider,cwd,id) DO UPDATE SET title=COALESCE(?4,title),
                base=COALESCE(?5,base),recent=excluded.recent WHERE archived=0",
            (p.name(),cwd,id,title,base))?;
        ensure!(changed == 1, "Restore the archived session first");
        Ok(())
    }
    fn set_archived(&self, p: Provider, cwd: &str, id: i64, archive: bool) -> Result<()> {
        let changed = self.session_db()?.execute(
            "UPDATE coding_sessions SET archived=?1 WHERE provider=?2 AND cwd=?3 AND id=?4
                AND master=0 AND archived<>?1",
            (archive, p.name(), cwd, id),
        )?;
        ensure!(
            changed == 1,
            "Session unavailable or already in requested state"
        );
        Ok(())
    }
}

pub type Live = Arc<Mutex<Agent>>;
pub struct Hub {
    pub provider: Provider,
    pub active: i64,
    cwd: String,
    local_base: String,
    owner: Option<Workspace>,
    agents: HashMap<i64, Live>,
    terminals: crate::pty::Terminals,
    pub runs: HashMap<i64, std::sync::Weak<crate::activity::Activity>>,
    pub web_results: HashMap<i64, tokio::sync::oneshot::Receiver<Result<Value>>>,
    pub web_requests: HashMap<i64, uuid::Uuid>,
    pub remote_runs: HashMap<u128, std::sync::Weak<crate::activity::Activity>>,
}
impl Hub {
    pub fn new(session: Session, provider: Provider) -> Self {
        let mut hub = Self {
            active: session.id,
            cwd: session.library.cwd.clone(),
            local_base: session.library.cwd.clone(),
            provider,
            owner: None,
            agents: HashMap::new(),
            terminals: Default::default(),
            runs: HashMap::new(),
            web_requests: HashMap::new(),
            web_results: HashMap::new(),
            remote_runs: HashMap::new(),
        };
        hub.insert(session);
        hub
    }
    fn insert(&mut self, session: Session) {
        // Persisted idle sessions can be reopened by ID without retaining their image buffers.
        if self.agents.len() >= 8 {
            self.agents.retain(|id, agent| {
                *id == self.active || Arc::strong_count(agent) > 1 || agent.try_lock().is_err()
            });
        }
        self.agents.insert(
            session.id,
            Arc::new(Mutex::new(Agent {
                session,
                provider: self.provider,
                api: None,
            })),
        );
    }
    pub fn attached(&self) -> bool {
        self.owner.is_some()
    }
    pub fn attach(&mut self, owner: Workspace) -> Result<()> {
        let mut guard = self.current()?.try_lock_owned().context("agent busy")?;
        guard.session.library.cwd = owner
            .sessions(self.provider, &self.cwd)?
            .iter()
            .find(|r| r["id"] == self.active)
            .and_then(|r| r["base"].as_str())
            .unwrap_or(&self.local_base)
            .to_string();
        guard.session.bind_transcript(&owner.dir, self.provider)?;
        owner.select(
            self.provider,
            &self.cwd,
            self.active,
            None,
            Some(&guard.session.library.cwd),
        )?;
        drop(guard);
        self.owner = Some(owner);
        Ok(())
    }
    pub fn restore(owner: &Workspace, p: Provider) -> Result<Option<Session>> {
        let cwd = std::env::current_dir()?.to_string_lossy().into_owned();
        let sessions = owner.sessions(p, &cwd)?;
        let Some(first) = sessions.first() else {
            return Ok(None);
        };
        Ok(Some(Session::by_id(
            crate::directory(p)?,
            &cwd,
            first["id"].as_i64().context("invalid session")?,
        )?))
    }
    fn owner(&self) -> Result<&Workspace> {
        self.owner.as_ref().context("set up an owner first")
    }
    fn list(&self) -> Result<Vec<Value>> {
        let mut rows = self.owner()?.sessions(self.provider, &self.cwd)?;
        for row in &mut rows {
            let id = row["id"].as_i64().context("session id")?;
            row["busy"] = json!(self.agents.get(&id).is_some_and(|a| a.try_lock().is_err()));
        }
        Ok(rows)
    }
    pub fn base(&self, id: i64) -> Result<String> {
        if !self.attached() && id == self.active {
            return Ok(self.local_base.clone());
        }
        let rows = self.list()?;
        let row = rows
            .iter()
            .find(|r| r["id"] == id)
            .context("unknown session")?;
        Ok(row["base"].as_str().unwrap_or(&self.cwd).to_string())
    }
    pub fn usage_sources(&self) -> Result<Vec<(Provider, Vec<i64>)>> {
        let owner = self.owner()?;
        let mut sources = vec![];
        for provider in crate::provider::ALL {
            let mut ids = owner
                .session_rows(provider, &self.cwd, None)?
                .iter()
                .filter_map(|r| r["id"].as_i64())
                .collect::<Vec<_>>();
            ids.sort_unstable();
            ids.dedup();
            if !ids.is_empty() {
                sources.push((provider, ids));
            }
        }
        Ok(sources)
    }
    pub fn snapshot(&self) -> Result<Value> {
        Ok(
            json!({"active":self.active,"sessions":self.list()?,"wallet":self.owner()?.address,"provider":self.provider.name(),"aiMode":crate::advisor::mode(self.provider),"cwd":self.base(self.active)?,"model":self.provider.model()}),
        )
    }
    pub fn current(&self) -> Result<Live> {
        self.agents
            .get(&self.active)
            .cloned()
            .context("missing active session")
    }
    pub fn get(&mut self, id: i64) -> Result<Live> {
        if let Some(a) = self.agents.get(&id) {
            return Ok(a.clone());
        }
        ensure!(
            self.list()?.iter().any(|v| v["id"] == id),
            "unknown session"
        );
        let mut session = Session::by_id(crate::directory(self.provider)?, &self.cwd, id)?;
        session.library.cwd = self.base(id)?;
        session.bind_transcript(&self.owner()?.dir, self.provider)?;
        self.insert(session);
        Ok(self.agents[&id].clone())
    }
    pub fn choose(
        &mut self,
        id: Option<i64>,
        title: Option<&str>,
        path: Option<&str>,
    ) -> Result<Value> {
        let owner = self.owner()?.clone();
        if let Some(id) = id
            && path.is_some()
        {
            ensure!(
                !self.terminals.active(id),
                "Use /pty stop before changing folders"
            );
        }
        let original = self.base(id.unwrap_or(self.active))?;
        let base = if let Some(path) = path {
            crate::project::workspace_dir(&original, path)?
        } else {
            original.clone()
        };
        let id = if let Some(id) = id {
            self.get(id)?;
            id
        } else {
            let mut s = crate::session(self.provider, false)?;
            s.bind_transcript(&owner.dir, self.provider)?;
            let id = s.id;
            self.insert(s);
            id
        };
        let mut agent = self.agents[&id].try_lock().ok();
        ensure!(
            agent.is_some() || base == original,
            "wait for the running task to finish"
        );
        owner.select(self.provider, &self.cwd, id, title, Some(&base))?;
        if let Some(agent) = agent.as_mut() {
            agent.session.library.cwd = base;
        }
        drop(agent);
        self.active = id;
        self.snapshot()
    }
    pub fn master(&mut self) -> Result<Value> {
        if let Some(row) = self.list()?.into_iter().find(|row| row["master"] == true) {
            return self.choose(
                Some(row["id"].as_i64().context("invalid master")?),
                None,
                None,
            );
        }
        self.choose(None, Some("Master"), Some(&self.cwd.clone()))?;
        self.owner()?.session_db()?.execute(
            "UPDATE coding_sessions SET master=1 WHERE provider=? AND cwd=? AND id=?",
            (self.provider.name(), &self.cwd, self.active),
        )?;
        self.snapshot()
    }
    pub fn configure(&mut self, p: Provider, v: &Value) -> Result<()> {
        if p == self.provider {
            return p.save(v);
        }
        ensure!(
            self.terminals.empty(),
            "Stop active terminals before switching providers"
        );
        ensure!(
            self.agents
                .values()
                .all(|a| Arc::strong_count(a) == 1 && a.try_lock().is_ok()),
            "wait for active sessions to finish"
        );
        let owner = self.owner()?.clone();
        let mut s = if let Some(s) = Self::restore(&owner, p)? {
            s
        } else {
            crate::session(p, false)?
        };
        s.library.cwd = owner
            .sessions(p, &self.cwd)?
            .iter()
            .find(|r| r["id"] == s.id)
            .and_then(|r| r["base"].as_str())
            .unwrap_or(&self.cwd)
            .to_string();
        s.bind_transcript(&owner.dir, p)?;
        p.save(v)?;
        owner.select(p, &self.cwd, s.id, None, None)?;
        self.agents.clear();
        self.web_requests.clear();
        self.web_results.clear();
        self.provider = p;
        self.active = s.id;
        self.insert(s);
        Ok(())
    }
    pub fn revise_context(&mut self, v: &Value) -> Result<Value> {
        let id = v["session"].as_i64().context("Missing session")?;
        anyhow::ensure!(
            v["provider"] == self.provider.name(),
            "Missing or changed provider"
        );
        self.base(id)?;
        anyhow::ensure!(
            !self.terminals.active(id),
            "Stop the terminal before editing history"
        );
        let live = self.get(id)?;
        let mut agent = live.try_lock().context("Session busy")?;
        let history = agent.history();
        anyhow::ensure!(
            v["revision"] == history["revision"],
            "History changed. Reload first."
        );
        let index = v["index"].as_u64().context("Missing message")?;
        anyhow::ensure!(
            history["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r[3] == index),
            "Missing message"
        );
        let rewind = match v["operation"].as_str() {
            Some("rewind") => true,
            Some("remove") => false,
            _ => anyhow::bail!("Invalid operation"),
        };
        agent.session.revise(index as usize, rewind)?;
        agent.api = None;
        self.web_requests.remove(&id);
        self.web_results.remove(&id);
        Ok(json!({"ok":true}))
    }

    pub fn clear_history(&mut self, id: i64) -> Result<()> {
        self.base(id)?;
        ensure!(
            !self.terminals.active(id),
            "Use /pty stop before clearing history"
        );
        let live = self.get(id)?;
        let mut agent = live.try_lock().context("Session busy")?;
        agent.session.clear_history()?;
        self.web_requests.remove(&id);
        self.web_results.remove(&id);
        agent.api = None;
        Ok(())
    }

    pub fn session_manager(&self) -> Result<Value> {
        let mut state = self.snapshot()?;
        state["archives"] = json!(self.owner()?.session_rows(
            self.provider,
            &self.cwd,
            Some(true)
        )?);
        Ok(state)
    }
    pub fn manage_archive(&mut self, id: i64, archive: bool) -> Result<Value> {
        self.archive(id, archive, true)?;
        self.snapshot()
    }
    fn archive(&mut self, id: i64, archive: bool, activate: bool) -> Result<String> {
        ensure!(!self.terminals.active(id), "Use /pty stop before archiving");
        ensure!(
            activate || id != self.active,
            "Switch to a different session first"
        );
        if let Some(agent) = self.agents.get(&id) {
            ensure!(
                agent.try_lock().is_ok() && Arc::strong_count(agent) == 1,
                "Session busy"
            );
        }
        let owner = self.owner()?.clone();
        if archive && id == self.active {
            let rows = self.list()?;
            ensure!(
                !rows.iter().any(|r| r["id"] == id && r["master"] == true),
                "Cannot archive the master session"
            );
            let next = rows
                .iter()
                .find(|r| r["id"] != id)
                .and_then(|r| r["id"].as_i64());
            self.choose(next, None, None)?;
        }
        if activate && !archive {
            let rows = owner.session_rows(self.provider, &self.cwd, Some(true))?;
            let row = rows
                .iter()
                .find(|r| r["id"] == id)
                .context("Unknown archived session")?;
            let mut session = Session::by_id(crate::directory(self.provider)?, &self.cwd, id)?;
            session.library.cwd = row["base"]
                .as_str()
                .context("Missing session folder")?
                .into();
            session.bind_transcript(&owner.dir, self.provider)?;
            owner.set_archived(self.provider, &self.cwd, id, false)?;
            self.insert(session);
            self.choose(Some(id), None, None)?;
        } else {
            owner.set_archived(self.provider, &self.cwd, id, archive)?;
            self.agents.remove(&id);
            self.runs.remove(&id);
            self.web_requests.remove(&id);
            self.web_results.remove(&id);
        }
        Ok(format!(
            "{} session #{id}",
            if archive { "Archived" } else { "Restored" }
        ))
    }
    pub fn route(&mut self, input: &str, session: i64) -> Result<Option<String>> {
        if crate::pty::matches(input) {
            let base = self.base(session)?;
            return self.terminals.handle(session, &base, input).map(Some);
        }
        if input.trim() == "/archives" {
            let rows = self
                .owner()?
                .session_rows(self.provider, &self.cwd, Some(true))?
                .into_iter()
                .map(|r| json!({"id":r["id"],"title":r["title"]}))
                .collect::<Vec<_>>();
            return Ok(Some(serde_json::to_string_pretty(&rows)?));
        }
        let mut words = input.split_whitespace();
        if let Some(action @ ("/archive" | "/unarchive")) = words.next() {
            let id = words.next().context("Expected a session ID")?.parse()?;
            ensure!(words.next().is_none(), "Expected one session ID");
            return self.archive(id, action == "/archive", false).map(Some);
        }
        if let Some(path) = crate::project::cd(input) {
            ensure!(
                !self.terminals.active(session),
                "Use /pty stop before changing folders"
            );
            let base = crate::project::workspace_dir(&self.base(session)?, &path)?;
            if self.attached() {
                self.choose(Some(session), None, Some(&base))?;
            } else {
                self.current()?.try_lock_owned()?.session.library.cwd = base.clone();
                self.local_base = base.clone();
            }
            return Ok(Some(base));
        }
        let state = if input == "/fork" || input.starts_with("/fork ") {
            let parent = self
                .get(session)?
                .try_lock_owned()
                .context("Parent session busy")?;
            let mut items = parent.session.items.clone();
            if let Some(n) = input.strip_prefix("/fork ") {
                let turn = n.trim().parse::<usize>()?;
                let end = items
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v["role"] == "user")
                    .nth(turn)
                    .map_or(items.len(), |(idx, _)| idx);
                ensure!(
                    turn > 0 && turn <= items.iter().filter(|v| v["role"] == "user").count(),
                    "Unknown turn"
                );
                items.truncate(end);
            }
            let base = parent.session.library.cwd.clone();
            drop(parent);
            let state = self.choose(None, Some(&format!("Fork of {session}")), Some(&base))?;
            let mut child = self.current()?.try_lock_owned()?;
            child.session.items = items;
            child.session.save(0)?;
            state
        } else if input == "/master" {
            self.master()?
        } else if input == "/sessions" {
            self.snapshot()?
        } else if let Some(title) = input.strip_prefix("/rename ") {
            self.choose(Some(session), Some(title), None)?
        } else if input == "/new" {
            self.choose(None, None, None)?
        } else if let Some(title) = input.strip_prefix("/new ") {
            self.choose(None, Some(title), None)?
        } else if let Some(id) = input.strip_prefix("/switch ") {
            self.choose(Some(id.trim().parse()?), None, None)?
        } else {
            return Ok(None);
        };
        Ok(Some(
            serde_json::to_string_pretty(&state["sessions"])?
                + &format!("\nActive session #{}", self.active),
        ))
    }
}

#[test]
fn vibe_sessions_are_independent_and_bounded() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace {
        address: "test".into(),
        dir: dir.path().into(),
    };
    let opened=ws.ssh(&json!({"action":"open-tab","host":"localhost","port":22,"user":"dev","label":"Demo","admin":true}))?;
    let id = &opened["rows"][0]["id"];
    ws.ssh(&json!({"action":"tab-folder","id":id,"cwd":"/work/demo"}))?;
    let duplicate = json!({"action":"duplicate-tab","id":id,"host":"ignored","admin":true});
    assert!(
        ws.ssh(&json!({"action":"duplicate-tab","id":"missing"}))
            .is_err()
    );
    for _ in 1..64 {
        ws.ssh(&duplicate)?;
    }
    assert!(ws.ssh(&duplicate).is_err());
    let saved = ws.ssh(&json!({"action":"tabs"}))?;
    let rows = saved["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 64);
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let uuid = uuid::Uuid::parse_str(row["id"].as_str().unwrap())?;
        assert_eq!(uuid.get_version_num(), 4);
        assert!(seen.insert(uuid));
        assert_eq!(row["host"], "localhost");
        assert_eq!(
            row["cwd"].as_str(),
            (row["id"] == *id).then_some("/work/demo")
        );
        assert_eq!(row["admin"] == true, row["id"] == *id);
    }
    Ok(())
}

#[test]
fn ssh_grid_reuses_ids_and_rejects_partial_allocations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace {
        address: "test".into(),
        dir: dir.path().into(),
    };
    let open = json!({"action":"open-tab","host":"localhost","user":"dev","port":22});
    let id = ws.ssh(&open)?["rows"][0]["id"].clone();
    ws.set_ssh_folder(id.as_str().unwrap(), "/work/demo")?;
    let grid = |side| ws.ssh(&json!({"action":"grid-tabs","side":side,"id":id}));
    assert!(grid(4).is_err());
    let four = grid(2)?;
    assert_eq!(four["rows"].as_array().unwrap().len(), 4);
    assert_eq!(four["rows"][0]["id"], id);
    assert_eq!(four["rows"][0]["cwd"], "/work/demo");
    assert!(four["rows"][1]["cwd"].is_null());
    let nine = grid(3)?;
    assert_eq!(nine["rows"].as_array().unwrap().len(), 9);
    assert_eq!(grid(2)?, four);
    ws.ssh(&json!({"action":"select-tab","id":nine["rows"][6]["id"]}))?;
    assert_eq!(grid(3)?, nine);
    let other = ws.ssh(&open)?["rows"][0]["id"].clone();
    for _ in 10..62 {
        ws.ssh(&open)?;
    }
    assert!(
        ws.ssh(&json!({"action":"grid-tabs","side":2,"id":other}))
            .is_err()
    );
    assert_eq!(
        ws.ssh(&json!({"action":"tabs"}))?["rows"]
            .as_array()
            .unwrap()
            .len(),
        62
    );
    Ok(())
}

#[test]
fn grid_layout_round_trips_and_rejects_partial_updates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace {
        address: "test".into(),
        dir: dir.path().into(),
    };
    let ids: Vec<_> = (0..64).map(|_| session_id()).collect();
    let mut positions = json!({"master":[-30000,30000]});
    for (i, id) in ids.iter().enumerate() {
        positions[id] = json!([i, -123]);
    }
    let layout =
        json!({"order":ids,"positions":positions,"camera":[1080,1920,1.25,-10,12],"vertical":true});
    ws.ssh(&json!({"action":"ssh-view","open":true,"vibe":true,"layout":layout}))?;
    let tabs = || ws.ssh(&json!({"action":"tabs"}));
    let saved = tabs()?;
    assert_eq!(saved["page"], "vibeShell");
    assert_eq!(saved["layout"]["order"], layout["order"]);
    assert_eq!(saved["layout"]["positions"].as_object().unwrap().len(), 65);
    assert_eq!(saved["layout"]["positions"][&ids[63]][0], 63.0);
    for bad in [
        json!({"order":[ids[0],ids[0]]}),
        json!({"order":[ids[0]],"positions":{(ids[1].clone()):[0,0]}}),
        json!({"positions":{"master":[30001,0]}}),
        json!({"camera":[100,100,0,0,0]}),
        json!({"order":(0..65).map(|_|session_id()).collect::<Vec<_>>()}),
    ] {
        assert!(
            ws.ssh(&json!({"action":"ssh-view","open":false,"layout":bad}))
                .is_err()
        );
        assert_eq!(tabs()?, saved);
    }
    ws.ssh(&json!({"action":"ssh-view","layout":{"order":ids}}))?;
    assert_eq!(tabs()?["layout"]["positions"], json!({}));
    Ok(())
}

#[test]
fn coding_sessions_migrate_once_and_restore_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace {
        address: "test".into(),
        dir: dir.path().into(),
    };
    let p = Provider::Ollama;
    let legacy = ws.dir.join("sessions.jsonl");
    fs::write(
        &legacy,
        r#"{"id":2,"title":"Two","base":"work","provider":"ollama","cwd":"root"}
{"id":1,"title":"One","provider":"ollama","cwd":"root","archived":true}
{"id":2,"title":"Master","provider":"openai","cwd":"root","master":true}"#,
    )?;
    assert_eq!(ws.sessions(p, "root")?[0]["base"], "work");
    ws.set_archived(p, "root", 2, true)?;
    assert!(ws.select(p, "root", 2, None, None).is_err());
    assert!(ws.set_archived(Provider::Openai, "root", 2, true).is_err());
    assert!(ws.set_archived(p, "other", 2, false).is_err());
    fs::write(legacy, "invalid stale backup")?;
    assert!(ws.sessions(p, "root")?.is_empty());
    assert_eq!(ws.session_rows(p, "root", Some(true))?.len(), 2);
    ws.set_archived(p, "root", 1, false)?;
    ws.set_archived(p, "root", 2, false)?;
    ws.select(p, "root", 1, Some("Renamed"), None)?;
    let rows = ws.sessions(p, "root")?;
    assert_eq!(rows[0]["title"], "Renamed");
    assert_eq!(rows[0]["base"], "root");
    assert_eq!(rows[1]["base"], "work");
    Ok(())
}

#[test]
fn coding_session_migration_rolls_back_and_retries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let ws = Workspace {
        address: "test".into(),
        dir: dir.path().into(),
    };
    let legacy = ws.dir.join("sessions.jsonl");
    let valid = json!({"id":1,"title":"Original","provider":"ollama","cwd":"project"});
    // Rows are imported in reverse order. Fail after one insert.
    fs::write(&legacy, format!("{{}}\n{valid}\n"))?;
    assert!(ws.session_db().is_err());
    let db = rusqlite::Connection::open(ws.dir.join("sessions.sqlite"))?;
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        0
    );
    drop(db);
    fs::write(&legacy, valid.to_string())?;
    let sessions = ws.sessions(Provider::Ollama, "project")?;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["title"], "Original");
    Ok(())
}
