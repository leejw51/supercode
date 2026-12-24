// Local file operations accept workspace-relative paths only. Never follow
// an external symlink or silently replace a concurrently edited version.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha3::{Digest, Sha3_256};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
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

struct Change {
    path: PathBuf,
    original: String,
    edited: String,
    permissions: fs::Permissions,
}

fn hash(s: &str) -> String {
    format!("{:x}", Sha3_256::digest(s.as_bytes()))
}

fn load(root: &Path, request: &Value) -> Result<(PathBuf, String, fs::Permissions)> {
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
    Ok((path, before, meta.permissions()))
}

fn prepare(root: &Path, request: &Value) -> Result<Change> {
    let (path, before, permissions) = load(root, request)?;
    let version = hash(&before);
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
    Ok(Change {
        path,
        original: before,
        edited: after,
        permissions,
    })
}

impl Change {
    fn install(&self, reverse: bool) -> Result<()> {
        let (expected, next) = if reverse {
            (&self.edited, &self.original)
        } else {
            (&self.original, &self.edited)
        };
        let path = &self.path;
        ensure!(path.canonicalize()? == *path, "File path changed");
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing parent")?)?;
        tmp.write_all(next.as_bytes())?;
        tmp.as_file().set_permissions(self.permissions.clone())?;
        tmp.as_file().sync_all()?;
        ensure!(
            path.canonicalize()? == *path
                && path.symlink_metadata()?.permissions() == self.permissions
                && fs::read_to_string(path)? == *expected,
            "File changed during edit"
        );
        tmp.persist(path)?;
        Ok(())
    }
}

fn commit(changes: &[Change]) -> Result<()> {
    for (index, change) in changes.iter().enumerate() {
        if let Err(err) = change.install(false) {
            let mut conflicts = vec![];
            for (i, done) in changes[..index].iter().enumerate().rev() {
                if done.install(true).is_err() {
                    conflicts.push(i + 1);
                }
            }
            ensure!(
                conflicts.is_empty(),
                "Edit {} failed. Inspect edits {:?} before retrying, rollback conflicted.",
                index + 1,
                conflicts
            );
            return Err(err.context(format!(
                "Edit {} failed. Earlier writes reverted.",
                index + 1
            )));
        }
    }
    Ok(())
}

pub fn apply(root: &Path, request: &Value) -> Result<Value> {
    let root = root.canonicalize()?;
    if request["op"] == "read" {
        let (_, before, _) = load(&root, request)?;
        let version = hash(&before);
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
    let batch = request["op"] == "batch";
    let edits = if batch {
        request["edits"]
            .as_array()
            .context("Missing edits")?
            .as_slice()
    } else {
        std::slice::from_ref(request)
    };
    ensure!((1..=32).contains(&edits.len()), "Expected 1 to 32 edits");
    let mut changes = vec![];
    let mut seen = std::collections::HashSet::new();
    let mut versions = vec![];
    for (i, edit) in edits.iter().enumerate() {
        let change = prepare(&root, edit).with_context(|| format!("Invalid edit {}", i + 1))?;
        ensure!(seen.insert(change.path.clone()), "Only one edit per path");
        versions.push(hash(&change.edited));
        changes.push(change);
    }
    commit(&changes)?;
    Ok(if batch {
        json!({"versions":versions,"replaced":changes.len()})
    } else {
        json!({"version":versions[0],"replaced":1})
    })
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

#[test]
fn batch_preflights_and_rolls_back_on_late_conflict() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().canonicalize()?;
    let a = root.join("a.txt");
    let b = root.join("b.txt");
    let edit = |name: &str| json!({"op":"replace","path":name,"old":"하이","new":"안녕","version":hash("하이")});
    let request = json!({"op":"batch","edits":[edit("a.txt"),edit("b.txt")]});
    fs::write(&a, "하이")?;
    for data in ["other", "binary\0", "하이"] {
        fs::write(&b, data)?;
        if data != "하이" {
            assert!(apply(&root, &request).is_err());
            assert_eq!(fs::read_to_string(&a)?, "하이");
        }
    }
    let changes = [
        prepare(&root, &edit("a.txt"))?,
        prepare(&root, &edit("b.txt"))?,
    ];
    fs::write(&b, "user edit")?;
    assert!(commit(&changes).is_err());
    assert_eq!(fs::read_to_string(&a)?, "하이");
    assert_eq!(fs::read_to_string(&b)?, "user edit");
    fs::write(&b, "하이")?;
    assert!(
        apply(
            &root,
            &json!({"op":"batch","edits":[edit("a.txt"),edit("a.txt")]})
        )
        .is_err()
    );
    assert_eq!(apply(&root, &request)?["replaced"], 2);
    assert_eq!(fs::read_to_string(&a)?, "안녕");
    assert_eq!(fs::read_to_string(&b)?, "안녕");
    Ok(())
}
