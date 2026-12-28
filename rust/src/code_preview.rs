// Display-only argument extraction. Never expand or execute streamed shell text.
use serde_json::{Value, json};
use std::time::Instant;

#[derive(Default)]
pub struct Draft {
    args: String,
    last: Option<Instant>,
}

impl Draft {
    pub fn delta(&mut self, fragment: &str) {
        if self.args.len() + fragment.len() > 256 * 1024 {
            self.args.clear();
            return;
        }
        self.args.push_str(fragment);
        if self.last.is_some_and(|t| t.elapsed().as_millis() < 75) {
            return;
        }
        self.last = Some(Instant::now());
        if let Some(cmd) = command_prefix(&self.args) {
            publish(&cmd);
        }
    }
}

// Only deserialize the command string, even when later fields have not arrived yet.
// A split escape or UTF-16 surrogate waits for the next event.
fn command_prefix(args: &str) -> Option<String> {
    let (_, field) = args.split_once("\"command\"")?;
    let value = field.trim_start().strip_prefix(':')?.trim_start();
    if !value.starts_with('"') {
        return None;
    }
    serde_json::Deserializer::from_str(&format!("{value}\""))
        .into_iter::<String>()
        .next()?
        .ok()
}

fn source(cmd: &str) -> Option<Value> {
    let mut preview = None;
    let mut lines = cmd.split_inclusive('\n');
    while let Some(line) = lines.next() {
        let Some((left, right)) = line.split_once("<<") else {
            continue;
        };
        let mut parts = right.split_whitespace();
        let mark = parts.next()?.trim_matches(['\'', '"']);
        if mark.is_empty() || !mark.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let header = format!("{} {}", left.trim(), parts.collect::<Vec<_>>().join(" "));
        let mut body = String::new();
        for row in lines.by_ref() {
            if row.trim_end_matches(['\r', '\n']) == mark {
                break;
            }
            // Never show a partial closing marker or a split sensitive line.
            if row.ends_with('\n') {
                body.push_str(row);
            }
        }
        let header = header.trim();
        let file = if let Some(rest) = header.strip_prefix("cat ") {
            rest.trim_start()
                .strip_prefix('>')?
                .trim_start_matches('>')
                .trim()
        } else if let Some(rest) = header.strip_prefix("tee ") {
            rest.trim()
        } else if header == "apply_patch" || header == "git apply" {
            "changes.diff"
        } else {
            continue;
        };
        let file = file.trim_matches(['\'', '"']);
        if body.trim().is_empty()
            || file.len() > 160
            || crate::edit::relative(file).is_err()
            || !file
                .chars()
                .all(|c| c.is_alphanumeric() || "._/-".contains(c))
        {
            continue;
        }
        let start = body.ceil_char_boundary(body.len().saturating_sub(16384));
        let code = &body[start..];
        preview =
            Some(json!({"file":file,"code":code,"line":1+body[..start].matches('\n').count()}));
    }
    preview
}

pub fn publish(cmd: &str) {
    let _ = crate::activity::CURRENT.try_with(|run| {
        if run.questions.is_none() || run.stop.is_cancelled() || !cmd.contains("<<") {
            return;
        }
        if let Some(value) = source(cmd)
            && crate::privacy::check_command(&value).is_ok()
        {
            *run.source.lock().unwrap() = Some(value);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_is_only_complete_source_lines() {
        let args = json!({"command":"cat > src/main.rs <<'EOF'\nfn main() { println!(\"하이\"); }\nEOF\ncargo test"}).to_string();
        let (partial, _) = args.split_once("EOF\\ncargo").unwrap();
        for s in [partial, args.as_str()] {
            let p = source(&command_prefix(s).unwrap()).unwrap();
            assert_eq!(p["file"], "src/main.rs");
            assert_eq!(p["code"], "fn main() { println!(\"하이\"); }\n");
        }
        assert!(command_prefix(r#"{"command":"cat \"#).is_none());
        assert!(source("cat <<'X' > .env\na\nX").is_none());
        assert!(source("cat > ../secret.rs <<END\na\nEND").is_none());
        assert!(source("echo hi; cat > foo <<END\na\nEND").is_none());
        assert!(source("python3 - <<PY\nprint(2)\nPY").is_none());
        assert_eq!(
            source("cat <<'EOF' > hello.py\nprint(1)\nEO").unwrap()["code"],
            "print(1)\n"
        );
    }
}

// Bounded task-local timeline. Keep raw commands, model summaries and stdout out of the feed.
#[derive(Default)]
pub struct Timeline {
    next: u64,
    patches: Vec<String>,
    steps: std::collections::VecDeque<Value>,
}

fn describe(phase: &str, cmd: &str) -> Value {
    let first = cmd.trim().lines().next().unwrap_or("");
    let tool = first.split_whitespace().next().unwrap_or("");
    let kind = match phase {
        "edit" | "artwork" => "edit",
        "debug" => "debug",
        "verify" | "playtest"
            if first
                .split_whitespace()
                .any(|s| matches!(s, "test" | "pytest" | "--test")) =>
        {
            "test"
        }
        "verify" | "playtest" => "run",
        _ if matches!(tool, "cat" | "head" | "tail" | "sed" | "less" | "nl") => "read",
        _ => "search",
    };
    let mut files = Vec::new();
    for token in first.split_whitespace().skip(1) {
        let path = token
            .trim_start_matches('>')
            .trim_matches(['\'', '"', ';', ',']);
        if !path.starts_with(['-', '.'])
            && path.len() <= 140
            && (matches!(path, "Makefile" | "Dockerfile" | "Justfile")
                || path.rsplit_once('.').is_some_and(|(base, ext)| {
                    !base.is_empty()
                        && !ext.is_empty()
                        && ext.len() <= 10
                        && ext.chars().any(char::is_alphabetic)
                }))
            && path
                .chars()
                .all(|c| c.is_alphanumeric() || "._/-".contains(c))
            && crate::edit::relative(path).is_ok()
            && !files.contains(&path)
        {
            files.push(path);
            if files.len() == 3 {
                break;
            }
        }
    }
    let mut step = json!({"kind":kind,"files":files,"worker":crate::activity::worker_number()});
    if !files.is_empty() && crate::privacy::check_command(&step).is_err() {
        step["files"] = json!([]);
    }
    step
}

impl Timeline {
    pub fn snapshot(&self) -> Value {
        json!({"steps":self.steps, "patches":self.patches})
    }
}

pub struct Step(crate::activity::Run, u64);
pub fn begin(phase: &str, command: &str) -> Option<Step> {
    let run = crate::activity::CURRENT.try_with(Clone::clone).ok()?;
    run.questions.as_ref()?;
    let mut item = describe(phase, command);
    let mut timeline = run.timeline.lock().unwrap();
    timeline.next += 1;
    let id = timeline.next;
    item["id"] = json!(id);
    if timeline.steps.len() == 64 {
        timeline.steps.pop_front();
    }
    timeline.steps.push_back(item);
    drop(timeline);
    Some(Step(run, id))
}
impl Step {
    pub fn finish(&self, success: bool) {
        if let Some(step) = self
            .0
            .timeline
            .lock()
            .unwrap()
            .steps
            .iter_mut()
            .find(|s| s["id"] == self.1)
        {
            step["state"] = json!(if success { "done" } else { "failed" });
        }
    }
}

#[test]
fn tracks_commands_without_forwarding_arguments() {
    let read = describe("inspect", "cat src/lib.rs .env ../private.rs");
    assert_eq!(read["kind"], "read");
    assert_eq!(read["files"], json!(["src/lib.rs"]));
    assert_eq!(describe("inspect", "rg --files")["kind"], "search");
    assert_eq!(describe("verify", "cargo test")["kind"], "test");
    assert_eq!(
        describe("edit", "cat > src/main.rs <<'EOF'\nsecret.rs\nEOF")["files"],
        json!(["src/main.rs"])
    );
}

// No extra files on disk. Compare explicitly named, small source files when
// private Git checkpoints aren't available.
pub struct Watch(std::path::PathBuf, Vec<(String, String)>);

fn read(root: &std::path::Path, name: &str) -> Option<String> {
    use std::io::Read;
    let file = root.join(crate::edit::relative(name).ok()?);
    let meta = match file.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(String::new()),
        _ => return None,
    };
    if !meta.is_file() || meta.len() > 128 * 1024 || file.canonicalize().ok()? != file {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(128 * 1024 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= 128 * 1024 && !text.contains('\0')).then_some(text)
}

pub fn enabled() -> bool {
    crate::activity::CURRENT
        .try_with(|a| a.questions.is_some())
        .unwrap_or(false)
        && crate::activity::worker_number().is_none()
}

impl Watch {
    pub fn start(cwd: &str, cmd: &str) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let root = std::path::Path::new(cwd).canonicalize().ok()?;
        if root.join(".git").is_dir() {
            return None;
        }
        let mut files = Vec::new();
        for line in cmd.lines().take(512) {
            let header = line.trim_start();
            if ![
                "cat ",
                "tee ",
                "sed ",
                "perl ",
                "echo ",
                "printf ",
                "*** Update File: ",
                "*** Add File: ",
            ]
            .iter()
            .any(|s| header.starts_with(s))
            {
                continue;
            }
            let action = describe("edit", header);
            for name in action["files"].as_array()?.iter().filter_map(Value::as_str) {
                if files.len() >= 8 {
                    break;
                }
                if !files.iter().any(|(path, _)| path == name)
                    && let Some(data) = read(&root, name)
                {
                    files.push((name.to_string(), data));
                }
            }
        }
        Some(Self(root, files))
    }
    pub fn finish(self) {
        for (name, a) in self.1 {
            let Some(b) = read(&self.0, &name) else {
                continue;
            };
            if let Some(delta) = changed_lines(&name, &a, &b) {
                publish_diff(delta);
            }
        }
    }
}
fn changed_lines(name: &str, a: &str, b: &str) -> Option<String> {
    if a == b {
        return None;
    }
    let old: Vec<_> = a.split_inclusive('\n').collect();
    let new: Vec<_> = b.split_inclusive('\n').collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let old = &old[head..];
    let new = &new[head..];
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut patch = format!(
        "diff --git a/{name} b/{name}\n@@ -{},{} +{},{} @@\n",
        head + 1,
        old.len() - tail,
        head + 1,
        new.len() - tail
    );
    for (sign, lines) in [('-', old), ('+', new)] {
        for line in &lines[..lines.len() - tail] {
            patch.push(sign);
            patch.push_str(line.trim_end_matches('\n'));
            patch.push('\n');
        }
    }
    Some(patch)
}

pub fn publish_diff(patch: String) {
    if patch.is_empty()
        || patch.len() > 32768
        || crate::privacy::check_command(&Value::String(patch.clone())).is_err()
    {
        return;
    }
    let _ = crate::activity::CURRENT.try_with(|run| {
        *run.source.lock().unwrap() = None;
        let mut t = run.timeline.lock().unwrap();
        if t.patches.iter().map(String::len).sum::<usize>() + patch.len() > 49152 {
            t.patches.clear();
        }
        t.patches.push(patch);
    });
}
#[test]
fn changes_are_scoped_and_not_whole_files() {
    let patch = changed_lines("a.rs", "A\nold\nC\n", "A\nnew\nC\n").unwrap();
    assert!(patch.ends_with("@@ -2,1 +2,1 @@\n-old\n+new\n"));
    assert!(changed_lines("a.rs", "A", "A").is_none());
    let root = tempfile::tempdir().unwrap();
    assert!(read(root.path(), "../outside").is_none());
    assert!(read(root.path(), ".env").is_none());
}

// Only stat literal workspace paths. The command and its exit code are not
// evidence that the filesystem changed. Never traverse a link or list a home.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Missing,
    File,
    Folder,
}
fn entry(root: &std::path::Path, name: &str) -> Option<Entry> {
    let mut path = root.to_owned();
    let mut result = Entry::Missing;
    for part in crate::edit::relative(name).ok()? {
        path.push(part);
        match path.symlink_metadata() {
            Ok(m) if m.is_symlink() => return None,
            Ok(m) if m.is_dir() => result = Entry::Folder,
            Ok(m) if m.is_file() => result = Entry::File,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Entry::Missing),
            _ => return None,
        }
    }
    Some(result)
}
pub struct PathWatch {
    root: std::path::PathBuf,
    before: std::collections::BTreeMap<String, Entry>,
}
impl PathWatch {
    pub fn start(cwd: &str, cmd: &str) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let mut candidates = Vec::new();
        for line in cmd.lines().take(256).flat_map(|s| s.split([';', '&', '|'])) {
            let mut tokens = line.split_whitespace();
            let tool = tokens.next().unwrap_or("");
            let path_args = matches!(
                tool,
                "mkdir"
                    | "rmdir"
                    | "rm"
                    | "touch"
                    | "mv"
                    | "cp"
                    | "tee"
                    | "install"
                    | "unlink"
                    | "***"
            );
            let mut redirect = false;
            for token in tokens {
                if candidates.len() >= 32 {
                    break;
                }
                if matches!(token, ">" | ">>") {
                    redirect = true;
                    continue;
                }
                if !path_args && !redirect && !token.starts_with('>') {
                    continue;
                }
                redirect = false;
                let name = token
                    .trim_start_matches('>')
                    .trim_matches(['\'', '"'])
                    .trim_start_matches("./");
                if name.len() > 160
                    || name.starts_with(['.', '-'])
                    || name.is_empty()
                    || !name
                        .chars()
                        .all(|c| c.is_alphanumeric() || "._/-".contains(c))
                    || crate::edit::relative(name).is_err()
                {
                    continue;
                }
                candidates.push(name);
            }
        }
        Self::paths(cwd, candidates)
    }
    pub fn paths<'a>(cwd: &str, names: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        let root = std::path::Path::new(cwd).canonicalize().ok()?;
        let mut before = std::collections::BTreeMap::new();
        for name in names.into_iter().take(32) {
            if name.len() > 160 || crate::edit::relative(name).is_err() {
                continue;
            }
            for part in std::path::Path::new(name).ancestors().take(8) {
                let path = part.to_str()?;
                if !path.is_empty()
                    && before.len() < 32
                    && !before.contains_key(path)
                    && let Some(kind) = entry(&root, path)
                {
                    before.insert(path.to_owned(), kind);
                }
            }
        }
        (!before.is_empty()).then_some(Self { root, before })
    }
    pub fn finish(self, step: Option<&Step>, success: bool) {
        let changes:Vec<_>=self.before.into_iter().filter_map(|(path,old)|{
            let new=entry(&self.root,&path)?;
            let (action,kind)=match (old,new){
                (Entry::Missing,Entry::File|Entry::Folder)=>("create",new),
                (Entry::File|Entry::Folder,Entry::Missing)=>("delete",old),
                _=>return None,
            };
            Some(json!({"path":path,"kind":if kind==Entry::File{"file"}else{"folder"},"action":action}))
        }).take(12).collect();
        if changes.is_empty() {
            return;
        }
        let changes = json!(changes);
        if crate::privacy::check_command(&changes).is_err() {
            return;
        }
        let manual = if step.is_none() {
            begin("edit", "")
        } else {
            None
        };
        if let Some(ref step) = manual {
            step.finish(success);
        }
        let Some(step) = step.or(manual.as_ref()) else {
            return;
        };
        if let Some(item) = step
            .0
            .timeline
            .lock()
            .unwrap()
            .steps
            .iter_mut()
            .find(|s| s["id"] == step.1)
        {
            item["changes"] = changes;
        }
    }
}

#[tokio::test]
async fn tracks_real_entries_only() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let cwd = root.path().to_str().unwrap();
    let run = crate::activity::Activity::web(false);
    run.clone()
        .scope(async {
            let create =
                PathWatch::start(cwd, "mkdir -p demo && touch demo/main.rs never_created").unwrap();
            std::fs::create_dir(root.path().join("demo"))?;
            std::fs::write(root.path().join("demo/main.rs"), "")?;
            create.finish(None, true);
            let delete = PathWatch::start(cwd, "rm demo/main.rs; rmdir demo").unwrap();
            std::fs::remove_file(root.path().join("demo/main.rs"))?;
            std::fs::remove_dir(root.path().join("demo"))?;
            delete.finish(None, true);
            assert!(PathWatch::start(cwd, "touch ../outside .env").is_none());
            Ok(())
        })
        .await?;
    let data = run.timeline.lock().unwrap().snapshot();
    for (i, action) in ["create", "delete"].iter().enumerate() {
        let changes = &data["steps"][i]["changes"];
        assert_eq!(changes.as_array().unwrap().len(), 2);
        assert_eq!(changes[0]["kind"], "folder");
        assert_eq!(changes[1]["kind"], "file");
        assert_eq!(changes[1]["action"], *action);
    }
    Ok(())
}
