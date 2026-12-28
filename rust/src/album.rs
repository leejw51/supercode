use crate::workspace::Workspace;
use anyhow::{Context, Result, ensure};
use axum::{
    body::Body,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use http_body_util::BodyExt;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const INLINE: u64 = 1024 * 1024;
pub fn guid() -> String {
    uuid::Builder::from_random_bytes(rand::random())
        .into_uuid()
        .to_string()
}
fn database(dir: &Path) -> Result<Connection> {
    let mut db = Connection::open(dir.join("album.db"))?;
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    crate::store::migrate(&tx, &[include_str!("album.sql")])?;
    tx.commit()?;
    Ok(db)
}
fn mime(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "pdf" => "application/pdf",
        "txt" | "md" | "csv" | "log" | "json" | "jsonl" | "rs" | "js" | "py" => "text/plain",
        _ => "application/octet-stream",
    }
}
fn index_book(tx: &Connection, id: &str, mut file: fs::File) -> Result<()> {
    file.rewind()?;
    let mut buf = vec![0; 65536];
    let mut page = tx.prepare("INSERT INTO pages(text) VALUES(?)")?;
    let mut chapter = tx.prepare("INSERT INTO chapters(page,guid) VALUES(?,?)")?;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buf[..n]);
        page.execute([text.as_ref()])?;
        chapter.execute(params![tx.last_insert_rowid(), id])?;
        if n == buf.len() {
            file.seek(SeekFrom::Current(-256))?;
        }
    }
    Ok(())
}
pub async fn save_recordings(owner: Workspace, run: &crate::activity::Run) -> Result<Vec<Value>> {
    let files = std::mem::take(&mut *run.recordings.lock().unwrap());
    let mut videos = Vec::new();
    for (name, file) in files {
        let body = Body::from_stream(tokio_util::io::ReaderStream::new(
            tokio::fs::File::from_std(file),
        ));
        videos.push(upload(owner.clone(), name, "#demo".into(), body).await?);
    }
    Ok(videos)
}

pub async fn upload(owner: Workspace, name: String, tags: String, mut body: Body) -> Result<Value> {
    ensure!(
        !name.is_empty()
            && name.len() <= 512
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control)
            && tags.len() <= 8192,
        "invalid file name or tags"
    );
    let dir = owner.dir.join("files");
    fs::create_dir_all(&dir)?;
    let tmp = tempfile::NamedTempFile::new_in(&dir)?;
    let mut file = tokio::fs::File::from_std(tmp.reopen()?);
    let mut size = 0u64;
    while let Some(frame) = body.frame().await {
        if let Ok(bytes) = frame?.into_data() {
            size += bytes.len() as u64;
            ensure!(size <= 8 * 1024 * 1024 * 1024, "8 GiB limit");
            file.write_all(&bytes).await?;
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);
    tokio::task::spawn_blocking(move || {
        let id = guid();
        let mut db = database(&owner.dir)?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mime = mime(&name);
        let text = if mime == "text/plain" && size <= INLINE {
            fs::read_to_string(tmp.path()).ok()
        } else {
            None
        };
        tx.execute(
            "INSERT INTO assets(guid,name,mime,bytes,tags,text) VALUES(?,?,?,?,?,?)",
            params![
                id,
                name,
                mime,
                size as i64,
                crate::library::hashtags(&tags),
                text
            ],
        )?;
        if mime == "text/plain" {
            index_book(&tx, &id, tmp.reopen()?)?;
        }
        let path = dir.join(&id);
        if text.is_none() {
            tmp.persist_noclobber(&path)?;
        }
        if let Err(e) = tx.commit() {
            if text.is_none() {
                let _ = fs::remove_file(path);
            }
            return Err(e.into());
        }
        Ok(json!({"id":id}))
    })
    .await?
}
pub fn list(owner: Workspace, v: &Value) -> Result<Value> {
    let db = database(&owner.dir)?;
    if v["action"] == "album-tag" {
        let tags = v["tags"].as_str().context("tags")?;
        ensure!(
            tags.len() <= 8192
                && db.execute(
                    "UPDATE assets SET tags=? WHERE guid=?",
                    params![
                        crate::library::hashtags(tags),
                        v["id"].as_str().context("id")?
                    ]
                )? == 1,
            "invalid tag or file"
        );
        return Ok(json!({}));
    }
    let q = v["q"].as_str().unwrap_or("").trim().to_lowercase();
    ensure!(q.len() < 1024, "query too long");
    let tags = crate::library::hashtags(&q);
    let terms = q
        .split_whitespace()
        .filter(|s| !s.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let search = if terms.is_empty() {
        "".to_owned()
    } else {
        String::from(
            " OR guid IN (SELECT guid FROM chapters JOIN pages ON pages.rowid=chapters.page WHERE pages MATCH ?4)",
        )
    };
    let sql = format!(
        "SELECT guid,name,mime,bytes,tags,created FROM assets WHERE NOT EXISTS (SELECT 1 FROM json_each(?1) WHERE instr(' '||tags||' ',' '||value||' ')=0) AND (instr(lower(name),?2)>0 {search}) ORDER BY created DESC,rowid DESC LIMIT 61 OFFSET ?3"
    );
    let mut stmt = db.prepare(&sql)?;
    stmt.raw_bind_parameter(
        1,
        serde_json::to_string(&tags.split_whitespace().collect::<Vec<_>>())?,
    )?;
    stmt.raw_bind_parameter(2, &terms)?;
    stmt.raw_bind_parameter(3, v["offset"].as_i64().unwrap_or(0))?;
    if !terms.is_empty() {
        stmt.raw_bind_parameter(4, format!("\"{}\"", terms.replace('"', "\"\"")))?;
    }
    let mut query = stmt.raw_query();
    let mut rows = vec![];
    while let Some(row) = query.next()? {
        rows.push(json!({"id":row.get::<_,String>(0)?,"name":row.get::<_,String>(1)?,"mime":row.get::<_,String>(2)?,"bytes":row.get::<_,i64>(3)?,"tags":row.get::<_,String>(4)?,"time":row.get::<_,i64>(5)?}));
    }
    let more = rows.len() > 60;
    rows.truncate(60);
    Ok(json!({"rows":rows,"more":more}))
}
fn range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (start, end) = if start.is_empty() {
        (size.saturating_sub(end.parse().ok()?), last)
    } else {
        (
            start.parse().ok()?,
            if end.is_empty() {
                last
            } else {
                last.min(end.parse().ok()?)
            },
        )
    };
    (start <= end).then_some((start, end))
}
pub async fn download(dir: PathBuf, id: String, headers: HeaderMap) -> Result<Response> {
    ensure!(uuid::Uuid::parse_str(&id)?.to_string() == id, "invalid id");
    let (mime, size, text) = tokio::task::spawn_blocking(move || {
        let db = database(&dir)?;
        let result = db.query_row(
            "SELECT mime,bytes,text FROM assets WHERE guid=?",
            [&id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )?;
        Ok::<_, anyhow::Error>((result.0, result.1, (result.2, dir.join("files").join(id))))
    })
    .await??;
    let mut response = Response::builder().header("accept-ranges", "bytes").header(
        "content-type",
        if mime == "text/plain" {
            "text/plain; charset=utf-8"
        } else {
            &mime
        },
    );
    let (start, len) = if let Some(value) = headers.get("range") {
        let Some((start, end)) = range(value.to_str()?, size) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [("content-range", format!("bytes */{size}"))],
            )
                .into_response());
        };
        response = response
            .status(206)
            .header("content-range", format!("bytes {start}-{end}/{size}"));
        (start, end - start + 1)
    } else {
        (0, size)
    };
    let body = if let (Some(data), _) = text {
        Body::from(
            data.into_bytes()
                .get(start as usize..(start + len) as usize)
                .context("bad size")?
                .to_vec(),
        )
    } else {
        let mut file = tokio::fs::File::open(text.1).await?;
        tokio::io::AsyncSeekExt::seek(&mut file, SeekFrom::Start(start)).await?;
        Body::from_stream(tokio_util::io::ReaderStream::new(file.take(len)))
    };
    Ok(response.header("content-length", len).body(body)?)
}
#[test]
fn media_ranges() {
    assert_eq!(range("bytes=2-4", 8), Some((2, 4)));
    assert_eq!(range("bytes=-3", 8), Some((5, 7)));
    assert_eq!(range("bytes=8-", 8), None);
    assert_eq!(range("bytes=1-", 0), None);
}
