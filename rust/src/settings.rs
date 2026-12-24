use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{env, fs, io::Write, path::PathBuf};

fn path() -> Result<PathBuf> {
    Ok(env::home_dir()
        .context("missing home")?
        .join(".supercode/settings.jsonl"))
}
pub(crate) fn read() -> Result<Value> {
    let path = path()?;
    let mut data = json!({});
    if path.try_exists()? {
        for line in fs::read_to_string(path)?
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let (key, value): (String, Value) = serde_json::from_str(line)?;
            data[key] = value;
        }
    }
    Ok(data)
}
pub fn get(key: &str) -> Option<String> {
    read().ok()?[key].as_str().map(str::to_owned)
}
pub fn update(fields: Value) -> Result<()> {
    let path = path()?;
    let dir = path.parent().unwrap();
    let _lock = crate::platform::lock(dir)?;
    let mut data = read()?;
    let values = data.as_object_mut().unwrap();
    values.extend(fields.as_object().unwrap().clone());
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    for entry in values.iter() {
        writeln!(tmp, "{}", serde_json::to_string(&entry)?)?
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
pub fn preferences(v: &Value) -> Result<Value> {
    if v["action"] == "preferences" {
        let lang = v["language"].as_str().unwrap_or_default();
        let theme = v["theme"].as_str().unwrap_or_default();
        let layout = v["layout"].as_str().unwrap_or_default();
        ensure!(
            matches!(lang, "en" | "ko" | "ja" | "yue" | "zh" | "cs" | "es")
                && matches!(theme, "dark" | "light")
                && matches!(layout, "vertical" | "horizontal"),
            "invalid preferences"
        );
        let mut ui = json!({"language":lang,"theme":theme,"layout":layout});
        for field in ["webFont", "sshFont"] {
            if let Some(name) = v[field].as_str() {
                ensure!(
                    name.len() <= 64
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b" -".contains(&b)),
                    "invalid font"
                );
                ui[field] = json!(name);
            }
        }
        for field in ["webSize", "sshSize"] {
            if let Some(size) = v[field].as_u64() {
                ui[field] = json!(size.clamp(11, 26));
            }
        }
        update(json!({"ui":ui}))?;
    }
    let data = read()?;
    Ok(json!({"ui":data["ui"]}))
}
