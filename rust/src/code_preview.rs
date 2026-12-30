// Display-only argument extraction. Never expand or execute streamed shell text.
use serde_json::{Value, json};

#[derive(Default)]
pub struct Draft {
    args: String,
}

impl Draft {
    pub fn delta(&mut self, fragment: &str) {
        if self.args.len() + fragment.len() > 256 * 1024 {
            self.args.clear();
            return;
        }
        self.args.push_str(fragment);
        // The preview exposes complete source lines only. Parse when a JSON
        // newline escape arrives, including escapes split across fragments.
        let start = self.args.len().saturating_sub(fragment.len() + 1);
        if !self.args.as_bytes()[start..]
            .windows(2)
            .any(|w| w == b"\\n")
        {
            return;
        }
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

pub fn discard_draft() {
    let _ = crate::activity::CURRENT.try_with(|run| {
        if run.live.borrow().get("draft").is_some_and(|v| !v.is_null()) {
            *run.source.lock().unwrap() = None;
            run.timeline.lock().unwrap().preview = None;
            run.live.send_modify(|feed| {
                feed.insert("draft".into(), std::sync::Arc::new(Value::Null));
            });
        }
    });
}

pub fn publish(cmd: &str) {
    let _ = crate::activity::CURRENT.try_with(|run| {
        if run.questions.is_none() || run.stop.is_cancelled() || !cmd.contains("<<") {
            return;
        }
        if let Some(value) = source(cmd)
            && crate::privacy::check_command(&value).is_ok()
        {
            let mut source = run.source.lock().unwrap();
            if source.as_ref() == Some(&value) {
                return;
            }
            *source = Some(value.clone());
            drop(source);
            run.live.send_modify(|feed| {
                feed.insert("draft".into(), std::sync::Arc::new(value.clone()));
            });
            run.timeline.lock().unwrap().preview = Some(value);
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
    preview: Option<Value>,
    steps: std::collections::VecDeque<Value>,
}

// UI metadata only. Never execute, rewrite, or forward command arguments.
// Be conservative about pipelines and error masking.
pub fn build_command(cmd: &str) -> bool {
    if cmd.contains(['|', ';', '\n', '`', '$', '#']) || cmd.replace("&&", "").contains('&') {
        return false;
    }
    cmd.split("&&").any(|part| {
        let Ok(words) = shell_words::split(part) else {
            return false;
        };
        let mut args = words
            .iter()
            .map(String::as_str)
            .skip_while(|a| a.contains('='));
        let Some(tool) = args.next().and_then(|x| x.rsplit('/').next()) else {
            return false;
        };
        let mut args = args.filter(|a| !a.starts_with('+'));
        match tool {
            "cargo" => matches!(args.next(), Some("build" | "b" | "rustc")),
            "go" | "dotnet" | "swift" | "zig" | "yarn" | "pnpm" | "make" => {
                matches!(args.next(), Some("build" | "compile"))
            }
            "npm" | "bun" => args.next() == Some("run") && args.next() == Some("build"),
            "cmake" => args.next() == Some("--build"),
            "rustc" | "clang" | "clang++" | "gcc" | "g++" | "cc" | "c++" | "javac" | "tsc" => args
                .any(|s| {
                    !s.starts_with('-')
                        && [".rs", ".cpp", ".cc", ".c", ".java", ".ts"]
                            .iter()
                            .any(|e| s.ends_with(e))
                }),
            _ => false,
        }
    })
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
        json!({"steps":self.steps, "patches":self.patches, "preview":self.preview})
    }
}

pub struct Step(crate::activity::Run, u64);
pub fn begin(phase: &str, command: &str) -> Option<Step> {
    let run = crate::activity::CURRENT.try_with(Clone::clone).ok()?;
    run.questions.as_ref()?;
    let mut item = describe(phase, command);
    if build_command(command) {
        item["build"] = json!(true);
    }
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
    // Match only text actually returned by a successful source read. Never
    // publish shell output, headers, secrets, or unrelated file contents.
    pub fn preview_read(&self, cwd: &str, output: &str) {
        let item = {
            let timeline = self.0.timeline.lock().unwrap();
            if !timeline.patches.is_empty()
                || timeline.preview.as_ref().is_some_and(|p| p["read"] != true)
            {
                return;
            }
            timeline
                .steps
                .iter()
                .find(|s| s["id"] == self.1 && s["kind"] == "read")
                .cloned()
        };
        let Some(item) = item else { return };
        let Some(name) = item["files"][0].as_str() else {
            return;
        };
        let Ok(root) = std::path::Path::new(cwd).canonicalize() else {
            return;
        };
        if let Some(preview) = read_excerpt(&root, name, output) {
            self.0.timeline.lock().unwrap().preview = Some(preview);
        }
    }

    pub fn finish(&self, success: bool) {
        self.finish_output(success, "");
    }
    pub fn finish_output(&self, success: bool, output: &str) {
        if let Some(step) = self
            .0
            .timeline
            .lock()
            .unwrap()
            .steps
            .iter_mut()
            .find(|s| s["id"] == self.1)
        {
            // Cargo run/test can also compile. A warm launch alone is not a build.
            if success
                && output
                    .lines()
                    .any(|l| l.trim_start().starts_with("Compiling "))
                && output
                    .lines()
                    .any(|l| l.trim_start().starts_with("Finished ") && l.contains("profile"))
            {
                step["build"] = json!(true);
            }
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

// Non-Git workspaces have no checkpoint diff. Compare the project around
// each edit, including scripts, chained commands and generated filenames.
type Inventory = std::collections::BTreeMap<String, (u64, Option<std::time::SystemTime>)>;
pub struct Watch {
    root: std::path::PathBuf,
    before: Inventory,
    originals: std::collections::HashMap<String, String>,
    complete: bool,
}

fn inventory(root: &std::path::Path) -> (Inventory, bool) {
    let mut files = Inventory::new();
    let mut dirs = vec![root.to_owned()];
    let mut budget = 4096;
    while let Some(dir) = dirs.pop() {
        if dir.canonicalize().ok().as_ref() != Some(&dir) {
            return (files, false);
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return (files, false);
        };
        for item in entries {
            if budget == 0 {
                return (files, false);
            }
            budget -= 1;
            let Ok(item) = item else {
                return (files, false);
            };
            let path = item.path();
            let Some(name) = path.strip_prefix(root).ok().and_then(|p| p.to_str()) else {
                continue;
            };
            if name.len() > 240
                || name.split('/').any(|part| part.starts_with('.'))
                || name.chars().any(char::is_control)
                || crate::edit::relative(name).is_err()
            {
                continue;
            }
            let Ok(meta) = path.symlink_metadata() else {
                return (files, false);
            };
            if meta.is_dir() {
                dirs.push(path);
            } else if meta.is_file() {
                files.insert(name.to_owned(), (meta.len(), meta.modified().ok()));
            }
        }
    }
    (files, true)
}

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
        let (before, complete) = inventory(&root);
        let mut originals = std::collections::HashMap::new();
        // Read only referenced originals. Unrelated files need metadata only.
        let mut remaining = 4 * 1024 * 1024;
        for (name, (size, _)) in before
            .iter()
            .filter(|(name, _)| cmd.contains(name.as_str()))
            .take(512)
        {
            if *size <= remaining && *size <= 128 * 1024 {
                remaining -= *size;
                if let Some(text) = read(&root, name) {
                    originals.insert(name.clone(), text);
                }
            }
        }
        Some(Self {
            root,
            before,
            originals,
            complete,
        })
    }
    pub fn finish(self, step: Option<&Step>) {
        let (after, complete) = inventory(&self.root);
        let mut changes: Vec<_> = after
            .iter()
            .filter(|(name, meta)| {
                let old = self.before.get(*name);
                old != Some(*meta) && (old.is_some() || self.complete)
            })
            .collect();
        changes.sort_by_key(|(_, meta)| meta.1);
        for (name, _) in changes {
            let old = self.before.get(name);
            let Some(text) = read(&self.root, name) else {
                continue;
            };
            if self.originals.get(name) == Some(&text) {
                continue;
            }
            let action = if old.is_none() && self.complete {
                "create"
            } else {
                "edit"
            };
            if let Some(step) = step {
                step.file_change(name, action);
            }
            let prior = self.originals.get(name).map(String::as_str).unwrap_or("");
            if let Some(delta) = changed_lines(name, prior, &text) {
                publish_diff(delta);
            }
        }
        if complete && let Some(step) = step {
            for name in self.before.keys().filter(|name| !after.contains_key(*name)) {
                step.file_change(name, "delete");
            }
        }
    }
}

impl Step {
    fn file_change(&self, name: &str, action: &str) {
        let change = json!({"path":name,"action":action,"kind":"file"});
        if crate::privacy::check_command(&change).is_err() {
            return;
        }
        let mut timeline = self.0.timeline.lock().unwrap();
        if let Some(item) = timeline.steps.iter_mut().find(|s| s["id"] == self.1) {
            if item["changes"].is_null() {
                item["changes"] = json!([]);
            }
            if let Some(list) = item["changes"].as_array_mut()
                && list.len() < 128
                && !list.iter().any(|v| v["path"] == name)
            {
                list.push(change);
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
        run.live.send_modify(|feed| {
            feed.insert("draft".into(), std::sync::Arc::new(Value::Null));
        });
        let mut t = run.timeline.lock().unwrap();
        if t.patches.iter().map(String::len).sum::<usize>() + patch.len() > 49152 {
            t.patches.clear();
        }
        t.preview = None;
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
async fn tracks_script_edits_without_git() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let cwd = root.path().to_str().unwrap();
    let run = crate::activity::Activity::web(false);
    let path = root.path();
    std::fs::write(path.join("main.go"), "package main\nold")?;
    std::fs::write(path.join("obsolete"), "old")?;
    run.clone()
        .scope(async {
            let step = begin("edit", "script main.go").unwrap();
            let watch = Watch::start(cwd, "script main.go").unwrap();
            std::fs::write(path.join("main.go"), "package main\nfunc main() {}")?;
            std::fs::remove_file(path.join("obsolete"))?;
            std::fs::write(path.join("index.html"), "<main>Demo</main>")?;
            std::fs::write(path.join(".env"), "ignored")?;
            std::fs::write(path.join("binary"), [0, 1, 2])?;
            watch.finish(Some(&step));
            Ok(())
        })
        .await?;
    let trace = run.timeline.lock().unwrap().snapshot();
    let patches = trace["patches"].as_array().unwrap();
    assert_eq!(patches.len(), 2);
    assert!(
        patches
            .iter()
            .any(|p| p.as_str().unwrap().contains("-old\n+func main()"))
    );
    let changes = trace["steps"][0]["changes"].as_array().unwrap();
    for (file, action) in [
        ("main.go", "edit"),
        ("index.html", "create"),
        ("obsolete", "delete"),
    ] {
        assert!(
            changes
                .iter()
                .any(|c| c["path"] == file && c["action"] == action)
        );
    }
    assert!(!trace.to_string().contains(".env"));
    Ok(())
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

fn read_excerpt(root: &std::path::Path, name: &str, output: &str) -> Option<Value> {
    let ext = name.rsplit_once('.')?.1;
    if !matches!(
        ext,
        "rs" | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "py"
            | "go"
            | "c"
            | "cpp"
            | "h"
            | "java"
            | "kt"
            | "swift"
            | "rb"
            | "html"
            | "css"
            | "vue"
            | "svelte"
            | "zig"
            | "cs"
            | "php"
            | "lua"
            | "dart"
            | "scala"
            | "sql"
    ) || name.split('/').any(|s| s.starts_with('.'))
    {
        return None;
    }
    let source = read(root, name)?;
    let output = output
        .get(..output.floor_char_boundary(output.len().min(16384)))?
        .trim_end();
    if output.trim().is_empty() {
        return None;
    }
    let start = source.find(output)?;
    if start > 0 && !source[..start].ends_with('\n') {
        return None;
    }
    let code = output.lines().take(64).collect::<Vec<_>>().join("\n");
    let preview =
        json!({"read":true,"file":name,"line":1+source[..start].matches('\n').count(),"code":code});
    crate::privacy::check_command(&preview).ok()?;
    Some(preview)
}

#[test]
fn only_matching_source_reads_are_visible() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("main.rs"), "// example\nfn main() {}\n").unwrap();
    let preview = read_excerpt(&root, "main.rs", "fn main() {}\n").unwrap();
    assert_eq!(preview["line"], 2);
    assert_eq!(preview["read"], true);
    assert!(read_excerpt(&root, "main.rs", "unrelated output").is_none());
    assert!(read_excerpt(&root, ".env", "secret").is_none());
}

#[tokio::test]
async fn build_signals_follow_real_step_status() -> anyhow::Result<()> {
    for cmd in [
        "cargo build --release",
        "cd app && npm run build",
        "rustc main.rs -o demo",
        "go build ./...",
    ] {
        assert!(build_command(cmd), "{cmd}");
    }
    for cmd in [
        "echo cargo build",
        "cargo build || true",
        "cargo test",
        "rustc --version",
        "cat main.rs",
        "cargo run",
    ] {
        assert!(!build_command(cmd), "{cmd}");
    }
    let run = crate::activity::Activity::web(false);
    run.clone()
        .scope(async {
            begin("verify", "cargo build").unwrap().finish(false);
            begin("verify", "cargo run")
                .unwrap()
                .finish_output(true, " Compiling demo v1\n Finished `dev` profile in 2s");
            begin("verify", "cargo run")
                .unwrap()
                .finish_output(true, " Finished `dev` profile in 0s");
            Ok(())
        })
        .await?;
    let steps = run.timeline.lock().unwrap().snapshot()["steps"].clone();
    assert_eq!(steps[0]["state"], "failed");
    assert_eq!(steps[1]["build"], true);
    assert!(steps[2]["build"].is_null());
    Ok(())
}
