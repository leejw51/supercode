// The history database holds references. Write and sync each file before committing its GUID.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha3::{Digest, Sha3_256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn dir(db: &Connection) -> Result<PathBuf> {
    Ok(Path::new(db.path().context("database path")?)
        .parent()
        .context("database folder")?
        .join("files"))
}
pub fn load(db: &Connection, guid: &str) -> Result<Vec<u8>> {
    ensure!(
        uuid::Uuid::parse_str(guid)?.to_string() == guid,
        "invalid file ID"
    );
    Ok(fs::read(dir(db)?.join(guid))?)
}
pub fn save(db: &Connection, bytes: &[u8]) -> Result<String> {
    let digest = format!("{:x}", Sha3_256::digest(bytes));
    if let Some(id) = db
        .query_row("SELECT guid FROM files WHERE digest=?", [&digest], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    {
        return Ok(id);
    }
    let dir = dir(db)?;
    fs::create_dir_all(&dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    let id = crate::album::guid();
    tmp.persist_noclobber(dir.join(&id))?;
    db.execute("INSERT INTO files VALUES(?,?)", params![digest, id])?;
    Ok(id)
}
pub fn images(db: &Connection, item: &mut Value, restore: bool) -> Result<bool> {
    let mut changed = false;
    if item["role"] != "user" {
        return Ok(false);
    }
    if let Some(parts) = item["content"].as_array_mut() {
        for p in parts {
            let Some(url) = p["image_url"].as_str() else {
                continue;
            };
            if restore {
                if let Some(id) = url.strip_prefix("supercode-file:") {
                    let data = load(db, id)?;
                    p["image_url"] = json!(format!(
                        "data:{};base64,{}",
                        crate::images::mime(&data)?,
                        STANDARD.encode(data)
                    ));
                }
            } else if let Some((_, encoded)) = url.split_once(";base64,") {
                let id = save(db, &STANDARD.decode(encoded)?)?;
                p["image_url"] = json!(format!("supercode-file:{id}"));
                changed = true;
            }
        }
    }
    Ok(changed)
}
pub fn migrate(db: &Connection) -> Result<()> {
    let mut q=db.prepare("SELECT id,data FROM records WHERE data IS NOT NULL AND (kind!='text' OR length(data)>1048576)")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let data = r.get_ref(1)?.as_blob()?;
        let id = save(db, data)?;
        db.execute("UPDATE records SET data=NULL,file_guid=?,file_size=?,body=CASE WHEN kind='text' THEN substr(body,1,8192) ELSE body END WHERE id=?",params![id,data.len() as i64,r.get::<_,i64>(0)?])?;
    }
    Ok(())
}
