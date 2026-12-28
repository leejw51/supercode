// Only terminal output reaches this archive. Replay text, never terminal instructions.
use anyhow::Result;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

// Every entry point to the account queue uses the same ordered migrations.
pub(crate) fn open(file: &Path) -> Result<Connection> {
    let mut db = Connection::open(file)?;
    db.busy_timeout(std::time::Duration::from_secs(4))?;
    let migrations = [
        include_str!("vibe-v1.sql"),
        include_str!("vibe-v2.sql"),
        include_str!("vibe-v3.sql"),
        include_str!("vibe-v4.sql"),
        include_str!("vibe-v5.sql"),
        include_str!("vibe-v6.sql"),
    ];
    if db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize != migrations.len()
    {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        crate::store::migrate(&tx, &migrations)?;
        tx.commit()?;
    }
    Ok(db)
}

#[derive(Default)]
enum Escape {
    #[default]
    Text,
    Start,
    Csi,
    String,
    End,
}
pub struct Archive {
    db: Connection,
    pub file: PathBuf,
    id: String,
    escape: Escape,
}
impl Archive {
    pub fn new(file: &Path, id: &str) -> Result<Self> {
        crate::platform::private_dir(file.parent().unwrap())?;
        let db = open(file)?;
        Ok(Self {
            db,
            file: file.into(),
            id: id.into(),
            escape: Escape::Text,
        })
    }
    pub fn append(&mut self, data: &[u8]) -> Result<()> {
        let mut plain = Vec::with_capacity(data.len());
        for &b in data {
            use Escape::*;
            self.escape = match (&self.escape, b) {
                (Text, 27) => Start,
                (Text, b'\r' | b'\n' | b'\t' | 32..=126 | 128..=255) => {
                    plain.push(b);
                    Text
                }
                (Start, b'[') => Csi,
                (Start, b']' | b'P' | b'_' | b'^') => String,
                (Csi, 64..=126) => Text,
                (Csi, _) => Csi,
                (String, 7) | (End, b'\\') => Text,
                (String, 27) => End,
                (String | End, _) => String,
                _ => Text,
            };
        }
        if !plain.is_empty() {
            self.db.execute(
                "INSERT INTO scrollback(stream,body) VALUES(?1,?2)",
                params![self.id, plain],
            )?;
        }
        Ok(())
    }
    pub fn last(&self) -> Result<i64> {
        Ok(self.db.query_row(
            "SELECT coalesce(max(seq),0) FROM scrollback WHERE stream=?1",
            [&self.id],
            |row| row.get(0),
        )?)
    }
    pub fn page(&self, after: i64, end: i64) -> Result<(i64, Vec<u8>)> {
        let mut stmt=self.db.prepare_cached("SELECT seq,body FROM scrollback WHERE stream=?1 AND seq>?2 AND seq<=?3 ORDER BY seq LIMIT 256")?;
        let mut rows = stmt.query(params![self.id, after, end])?;
        let mut seq = after;
        let mut buf = vec![];
        while let Some(row) = rows.next()? {
            seq = row.get(0)?;
            buf.extend(row.get::<_, Vec<u8>>(1)?);
            if buf.len() >= 65536 {
                break;
            }
        }
        Ok((seq, buf))
    }
}

#[test]
fn output_survives_reopen_without_escape_sequences() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("queue.sqlite");
    let mut a = Archive::new(&path, "a")?;
    a.append(b"hello\x1b]52;c;")?;
    a.append(b"clipboard\x07\x1b[31m")?;
    a.append("하이".as_bytes())?;
    drop(a);
    let b = Archive::new(&path, "b")?;
    assert_eq!(b.last()?, 0);
    let a = Archive::new(&path, "a")?;
    assert_eq!(a.page(0, a.last()?)?.1, "hello하이".as_bytes());
    Ok(())
}

#[test]
fn pages_replay_more_than_four_megabytes_and_clear_only_one_account() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let account = crate::workspace::Workspace {
        dir: dir.path().join("one"),
        address: "desktop".into(),
    };
    let mut first = Archive::new(&account.dir.join("vibeshell/queue.sqlite"), "one")?;
    let mut other = Archive::new(&dir.path().join("other/queue.sqlite"), "one")?;
    other.append(b"other")?;
    let line = vec![b'a'; 65536];
    for _ in 0..66 {
        first.append(&line)?;
    }
    let end = first.last()?;
    let mut seq = 0;
    let mut size = 0;
    while seq < end {
        let (next, page) = first.page(seq, end)?;
        assert!(next > seq);
        seq = next;
        size += page.len();
    }
    assert_eq!(size, 66 * line.len());
    let db = &first.db;
    db.execute_batch(
        "INSERT INTO ssh_terminals(id,config) VALUES('one','{}');
        INSERT INTO scrollback(stream,body) VALUES('two','peer'),('master','prompt');
        INSERT INTO master_goals VALUES('batch','prompt');",
    )?;
    let clear = |action: &str, id: &str| {
        crate::vibe::handle(
            account.clone(),
            &serde_json::json!({"action":action,"id":id}),
        )
    };
    assert!(clear("vibe-clear-node", "master").is_err());
    assert!(clear("vibe-clear-node", "unknown").is_err());
    clear("vibe-clear-node", "one")?;
    assert_eq!(first.last()?, 0);
    let count = |table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })
    };
    assert_eq!(count("scrollback")?, 2);
    assert_eq!(count("master_goals")?, 1);
    clear("vibe-clear-master", "")?;
    assert_eq!(count("master_goals")?, 0);
    assert_eq!(count("scrollback")?, 1);
    assert_eq!(count("ssh_terminals")?, 1);
    crate::vibe::handle(account, &serde_json::json!({"action":"vibe-clear"}))?;
    assert_eq!(first.last()?, 0);
    assert_eq!(count("scrollback")?, 0);
    assert!(other.last()? > 0);
    Ok(())
}
