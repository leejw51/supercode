use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};

pub struct Library {
    pub db: Connection,
    pub cwd: String,
}

// Index only user-visible material. Opaque reasoning and authentication data stay out of search.
pub fn index(db: &Connection, cwd: &str, session: i64, time: u64, item: &Value) -> Result<()> {
    let insert = |kind: &str, title: &str, body: &str, mime: Option<&str>, data: Option<&[u8]>| {
        let guid = data.map(|b| crate::files::save(db, b)).transpose()?;
        db.execute("INSERT INTO records(cwd,session,created,kind,title,body,mime,file_guid,file_size) VALUES(?,?,?,?,?,?,?,?,?)",
            params![cwd,session,time as i64,kind,title,body,mime,guid,data.map(|b|b.len() as i64)])?;
        Ok::<_, anyhow::Error>(())
    };
    let content = &item["content"];
    let text = || {
        content.as_str().map(str::to_owned).unwrap_or_else(|| {
            content
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p["text"].as_str().or_else(|| p["refusal"].as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        })
    };
    if item["role"] == "user" {
        let prompt = text();
        insert("prompt", "User prompt", &prompt, None, None)?;
        for (i, url) in content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["image_url"].as_str())
            .enumerate()
        {
            if let Some((_, encoded)) = url.split_once(";base64,") {
                let data = STANDARD.decode(encoded)?;
                let mime = crate::images::mime(&data)?;
                insert(
                    "image",
                    &format!("Session {session} · image {} · {mime}", i + 1),
                    &prompt,
                    Some(mime),
                    Some(&data),
                )?;
            }
        }
    } else {
        match item["type"].as_str() {
            Some("function_call") if item["name"] == "ask_user" => {
                insert(
                    "question",
                    "Decision",
                    item["arguments"].as_str().unwrap_or_default(),
                    None,
                    None,
                )?;
            }
            Some("function_call") => {
                let raw = item["arguments"].as_str().unwrap_or("");
                let args: Value = serde_json::from_str(raw).unwrap_or_default();
                insert(
                    "command",
                    "Bash",
                    args["command"].as_str().unwrap_or(raw),
                    None,
                    None,
                )?;
            }
            Some("function_call_output") => {
                insert(
                    "output",
                    "Bash output",
                    item["output"].as_str().unwrap_or(""),
                    None,
                    None,
                )?;
            }
            Some("message") => {
                insert("answer", "Supercode", &text(), None, None)?;
            }
            _ => {}
        }
    }
    Ok(())
}

impl Library {
    pub fn upload(&self, name: &str, bytes: &[u8], caption: &str) -> Result<i64> {
        ensure!(
            !name.trim().is_empty() && name.len() <= 512 && !name.contains(['/', '\\', '\0']),
            "invalid file name"
        );
        ensure!(bytes.len() <= crate::images::LIMIT, "file exceeds 8 MiB");
        ensure!(caption.len() <= 8192, "caption too long");
        let (kind, mime, body) = if let Ok(mime) = crate::images::mime(bytes) {
            ("image", mime, caption.to_owned())
        } else if let Ok(text) = std::str::from_utf8(bytes)
            && !text.contains('\0')
        {
            (
                "text",
                "text/plain",
                if caption.is_empty() {
                    text.to_owned()
                } else {
                    format!("{caption}\n{text}")
                },
            )
        } else {
            ("file", "application/octet-stream", caption.to_owned())
        };
        let tx = self.db.unchecked_transaction()?;
        let external = kind != "text" || bytes.len() > 1024 * 1024;
        let guid = if external {
            Some(crate::files::save(&tx, bytes)?)
        } else {
            None
        };
        let body = if external {
            body.chars().take(8192).collect()
        } else {
            body
        };
        tx.execute("INSERT INTO records(cwd,kind,title,body,mime,data,file_guid,file_size) VALUES(?,?,?,?,?,?,?,?)",
            params![self.cwd,kind,name,body,mime,(!external).then_some(bytes),guid,bytes.len() as i64])?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn search(
        &self,
        q: &str,
        kind: &str,
        session: Option<i64>,
        offset: u32,
        limit: u32,
    ) -> Result<Value> {
        ensure!(
            (1..=100).contains(&limit) && q.len() <= 512,
            "limit must be 1–100 and query at most 512 bytes"
        );
        // Treat user input as literal terms, never as FTS operators or SQL.
        self.sync_tags()?;
        let tags = hashtags(q);
        let terms = q
            .split_whitespace()
            .filter(|s| !s.starts_with('#'))
            .map(|s| format!("\"{}\"*", s.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        let (join, filter, preview) = if terms.is_empty() {
            ("", "?4=''", "substr(r.body,1,240)")
        } else {
            (
                "JOIN record_search ON record_search.rowid=r.id",
                "record_search MATCH ?4",
                "substr(snippet(record_search,1,'','','…',28),1,320)",
            )
        };
        let clause = format!(
            "FROM records r {join} WHERE (?1='' OR r.cwd=?1) AND NOT EXISTS(SELECT 1 FROM json_each(?5) WHERE instr(' '||r.tags||' '||r.hashtags||' ',' '||value||' ')=0) AND (?2='' OR r.kind=?2) AND (?3 IS NULL OR r.session=?3) AND {filter}"
        );
        let tags = serde_json::to_string(&tags.split_whitespace().collect::<Vec<_>>())?;
        let total: i64 = self.db.query_row(
            &format!("SELECT count(*) {clause}"),
            params![self.cwd, kind, session, terms, tags],
            |r| r.get(0),
        )?;
        let sql=format!("SELECT r.id,r.created,r.kind,r.title,r.session,r.mime,coalesce(r.file_size,length(r.data),length(cast(r.body as blob))),{preview},r.cwd,r.tags,r.hashtags
            {clause} ORDER BY r.created DESC,r.id DESC LIMIT ?6 OFFSET ?7");
        let mut stmt = self.db.prepare(&sql)?;
        let rows=stmt.query_map(params![self.cwd,kind,session,terms,tags,limit,offset],|r|Ok(json!({
            "id":r.get::<_,i64>(0)?,"time":r.get::<_,i64>(1)?,"kind":r.get::<_,String>(2)?,
            "title":r.get::<_,String>(3)?,"session":r.get::<_,Option<i64>>(4)?,"mime":r.get::<_,Option<String>>(5)?,
            "bytes":r.get::<_,i64>(6)?,"preview":r.get::<_,String>(7)?,"project":r.get::<_,String>(8)?,"tags":r.get::<_,String>(9)?,"hashtags":r.get::<_,String>(10)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"total":total,"rows":rows,"offset":offset,"limit":limit}))
    }

    pub fn record(&self, id: i64, include_data: bool) -> Result<Value> {
        self.sync_tags()?;
        let (mut result,guid)=self.db.query_row("SELECT created,kind,title,session,body,mime,CASE WHEN ? THEN data END,cwd,tags,hashtags,file_guid FROM records WHERE id=? AND (?3='' OR cwd=?3)",
            params![include_data,id,self.cwd],|r|Ok((json!({
                "id":id,"time":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,
                "session":r.get::<_,Option<i64>>(3)?,"body":r.get::<_,String>(4)?,"mime":r.get::<_,Option<String>>(5)?,
                "project":r.get::<_,String>(7)?,"tags":r.get::<_,String>(8)?,"hashtags":r.get::<_,String>(9)?,"data":r.get::<_,Option<Vec<u8>>>(6)?.map(|bytes|STANDARD.encode(bytes))
            }),r.get::<_,Option<String>>(10)?))).context("record not found in this project")?;
        if include_data && let Some(id) = guid {
            result["data"] = json!(STANDARD.encode(crate::files::load(&self.db, &id)?));
        }
        Ok(result)
    }

    pub fn export(&self, id: i64, path: &Path) -> Result<()> {
        let result = self.record(id, true)?;
        let data = match result["data"].as_str() {
            Some(encoded) => STANDARD.decode(encoded)?,
            None => result["body"].as_str().unwrap_or("").as_bytes().to_vec(),
        };
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?
            .write_all(&data)?;
        Ok(())
    }

    pub fn dashboard(&self) -> Result<Value> {
        let mut counts = json!({});
        let mut sizes = json!({});
        let mut stmt=self.db.prepare("SELECT kind,count(*),sum(coalesce(file_size,length(data),length(cast(body as blob)))) FROM records WHERE cwd=? GROUP BY kind")?;
        let mut rows = stmt.query([&self.cwd])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            counts[&kind] = json!(row.get::<_, i64>(1)?);
            sizes[&kind] = json!(row.get::<_, i64>(2)?);
        }
        let sessions: i64 = self.db.query_row(
            "SELECT count(DISTINCT session) FROM records WHERE cwd=?",
            [&self.cwd],
            |r| r.get(0),
        )?;
        let mut stmt=self.db.prepare("SELECT session,max(created),count(*), (SELECT substr(body,1,120) FROM records p WHERE p.session=r.session AND p.cwd=r.cwd AND p.kind='prompt' ORDER BY p.id LIMIT 1)
            FROM records r WHERE cwd=? AND session IS NOT NULL GROUP BY session ORDER BY max(created) DESC,session DESC LIMIT 8")?;
        let recent=stmt.query_map([&self.cwd],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"time":r.get::<_,i64>(1)?,"count":r.get::<_,i64>(2)?,"title":r.get::<_,Option<String>>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(json!({"counts":counts,"sizes":sizes,"sessions":sessions,"recent":recent}))
    }
}

impl Library {
    pub fn slash(&self, input: &str) -> Option<Result<String>> {
        if input == "/library" || input.starts_with("/library ") {
            return Some(worldwide(input[8..].trim(), "", None, 0, 12).map(|v| v.to_string()));
        }
        let query = if input == "/search" {
            ""
        } else {
            input.strip_prefix("/search ")?
        };
        Some(
            self.search(query, "", None, 0, 12)
                .map(|result| result.to_string()),
        )
    }
}

pub(crate) fn hashtags(text: &str) -> String {
    let tags = text
        .split_whitespace()
        .filter_map(|word| {
            let word = word.strip_prefix('#')?;
            let end = word
                .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
                .unwrap_or(word.len());
            (end > 0 && end <= 128).then(|| format!("#{}", word[..end].to_lowercase()))
        })
        .take(256)
        .collect::<std::collections::BTreeSet<_>>();
    tags.into_iter().collect::<Vec<_>>().join(" ")
}
impl Library {
    fn sync_tags(&self) -> Result<()> {
        if !self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE hashtags IS NULL)",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(());
        }
        let tx = self.db.unchecked_transaction()?;
        {
            let mut query =
                tx.prepare("SELECT id,title,body FROM records WHERE hashtags IS NULL")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let tags = hashtags(&format!(
                    "{} {}",
                    row.get_ref(1)?.as_str()?,
                    row.get_ref(2)?.as_str()?
                ));
                tx.execute(
                    "UPDATE records SET hashtags=? WHERE id=?",
                    params![tags, row.get::<_, i64>(0)?],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn tag(&self, id: i64, labels: &str) -> Result<Value> {
        ensure!(labels.len() <= 2048, "tags too long");
        let tags = hashtags(labels);
        ensure!(
            labels.trim().is_empty() || !tags.is_empty(),
            "use #hashtags separated by spaces"
        );
        ensure!(
            self.db.execute(
                "UPDATE records SET tags=? WHERE id=? AND (?3='' OR cwd=?3)",
                params![tags, id, self.cwd]
            )? == 1,
            "record not found"
        );
        Ok(json!({"id":id,"tags":tags}))
    }
}

pub fn worldwide(
    q: &str,
    kind: &str,
    session: Option<i64>,
    offset: u32,
    limit: u32,
) -> Result<Value> {
    ensure!((1..=100).contains(&limit), "invalid limit");
    let mut total = 0;
    let mut rows = vec![];
    let mut sources = Vec::new();
    for provider in crate::provider::ALL {
        let dir = crate::directory(provider)?;
        if dir.join("history.db").try_exists()? {
            let lib = Library::open(&dir, "")?;
            let page = lib.search(q, kind, session, 0, limit)?;
            total += page["total"].as_u64().unwrap();
            sources.push((provider, lib, page, 0usize));
        }
    }
    // Merge already ordered pages without loading entire databases.
    for pos in 0..offset.saturating_add(limit) {
        let Some((provider, lib, page, i)) = sources
            .iter_mut()
            .filter(|(_, _, p, i)| !p["rows"][*i].is_null())
            .max_by_key(|(_, _, p, i)| {
                (p["rows"][*i]["time"].as_i64(), p["rows"][*i]["id"].as_i64())
            })
        else {
            break;
        };
        if pos >= offset {
            let mut row = page["rows"][*i].take();
            row["provider"] = json!(provider.name());
            rows.push(row)
        }
        *i += 1;
        if *i == limit as usize {
            *page = lib.search(
                q,
                kind,
                session,
                page["offset"].as_u64().unwrap() as u32 + limit,
                limit,
            )?;
            *i = 0;
        }
    }
    Ok(json!({"total":total,"rows":rows,"offset":offset,"limit":limit}))
}
