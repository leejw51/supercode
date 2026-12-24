// Local file operations accept workspace-relative paths only. Never follow
// an external symlink or silently replace a concurrently edited version.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha3::{Digest, Sha3_256};
use std::{
    fs,
    io::Write,
    path::{Component, Path},
};

pub fn relative(raw: &str) -> Result<&Path> {
    let path = Path::new(raw);
    ensure!(
        !raw.is_empty()
            && !raw.contains(['\\', ':', '\0'])
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "Expected a workspace-relative file"
    );
    ensure!(
        !crate::checkpoint::excluded(raw),
        "Protected or ignored filename"
    );
    Ok(path)
}

pub fn apply(root: &Path, request: &Value) -> Result<Value> {
    let root = root.canonicalize()?;
    let name = request["path"].as_str().context("Missing path")?;
    let path = root.join(relative(name)?);
    ensure!(path.canonicalize()? == path, "Links are not supported");
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 1024 * 1024,
        "Expected a regular UTF-8 file up to 1 MiB"
    );
    let before = fs::read_to_string(&path)?;
    ensure!(!before.contains('\0'), "Binary file");
    let hash = |s: &str| format!("{:x}", Sha3_256::digest(s.as_bytes()));
    let version = hash(&before);
    if request["op"] == "read" {
        let from = request["line"].as_u64().unwrap_or(1);
        let limit = request["limit"].as_u64().unwrap_or(100);
        ensure!(from > 0 && (1..=500).contains(&limit), "Invalid line range");
        let lines = before
            .lines()
            .skip(usize::try_from(from - 1)?)
            .take(limit as usize)
            .collect::<Vec<_>>();
        return Ok(json!({"version":version,"line":from,"lines":lines}));
    }
    ensure!(
        request["op"] == "replace" && request["version"] == version,
        "Missing operation or stale version. Read again."
    );
    let old = request["old"].as_str().context("Missing old text")?;
    let new = request["new"].as_str().context("Missing replacement")?;
    let at = before.find(old).context("Text not found")?;
    ensure!(
        !old.is_empty() && Some(at) == before.rfind(old),
        "Expected one unique match"
    );
    let after = before.replacen(old, new, 1);
    ensure!(
        after.len() <= 1024 * 1024 && !after.contains('\0'),
        "Invalid replacement"
    );
    let parent = path.parent().context("Missing parent")?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(after.as_bytes())?;
    tmp.as_file().set_permissions(meta.permissions())?;
    tmp.as_file().sync_all()?;
    ensure!(
        path.canonicalize()? == path && fs::read_to_string(&path)? == before,
        "File changed during edit"
    );
    tmp.persist(path)?;
    Ok(json!({"version":hash(&after),"replaced":1}))
}

#[test]
fn safe_edit_preserves_unicode_and_rejects_stale_input() -> Result<()> {
    let d = tempfile::tempdir()?;
    let path = d.path().join("a.txt");
    fs::write(&path, "하이\nabcabc\n")?;
    let run = |v| apply(d.path(), &v);
    let info = run(json!({"op":"read","path":"a.txt"}))?;
    let mut req =
        json!({"op":"replace","path":"a.txt","old":"abc","new":"ok","version":info["version"]});
    assert!(run(req.clone()).is_err());
    req["old"] = json!("하이");
    run(req.clone())?;
    assert!(run(req).is_err());
    assert_eq!(fs::read_to_string(path)?, "ok\nabcabc\n");
    for name in ["../a", "/a", ".env", "a/.git/config", "x/../../a"] {
        assert!(relative(name).is_err());
    }
    Ok(())
}
