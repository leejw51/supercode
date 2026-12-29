// Preflight common data-loss commands before any part of a script starts.
// This is a conservative check of visible shell text, not an interpreter.
use anyhow::{Result, ensure};

pub const BLOCKED: &str = "Blocked before execution to protect user data. Preserve existing files and work in a fresh path. Do not bypass the check.";

pub fn check(command: &str) -> Result<()> {
    if crate::probe::matches(command) {
        let (_, text) = command
            .trim()
            .split_once(char::is_whitespace)
            .ok_or_else(|| anyhow::anyhow!("Expected probe parameters"))?;
        let spec: serde_json::Value = serde_json::from_str(text)?;
        for key in ["start", "ready", "check"] {
            if let Some(script) = spec[key].as_str() {
                inspect(script, 0)?;
            }
        }
        return Ok(());
    }
    inspect(command, 0)
}

fn inspect(script: &str, depth: u8) -> Result<()> {
    ensure!(depth < 8, "{BLOCKED}");
    let script = script.replace("\\\n", "");
    for (index, line) in script.lines().enumerate() {
        // Preserve quoted arguments so e.g. printing an example remains safe.
        let compact = line.split_whitespace().collect::<String>();
        ensure!(
            ![
                "os.remove(",
                "os.unlink(",
                "shutil.rmtree(",
                ".unlink(",
                "fs.rmSync(",
                "fs.unlinkSync(",
                "fs.rmdirSync("
            ]
            .iter()
            .any(|op| compact.contains(op)),
            "{BLOCKED} File removal in script on logical line {}. Nothing ran. Omit cleanup and deletion even in generated test files. For SQLite use a new path such as 'test-' + uuid.uuid4().hex + '.db' per test run.",
            index + 1
        );
        let spaced = line.replace([';', '|', '&', '(', ')', '`'], " ; ");
        let words = shell_words::split(&spaced)
            .unwrap_or_else(|_| spaced.split_whitespace().map(str::to_owned).collect());
        for part in words.split(|word| word == ";") {
            let mut args = part.iter().map(String::as_str);
            while let Some(word) = args.next() {
                let exe = word.rsplit('/').next().unwrap_or(word);
                if word.contains('=')
                    || word.starts_with('-')
                    || matches!(
                        exe,
                        "if" | "then"
                            | "else"
                            | "elif"
                            | "while"
                            | "do"
                            | "!"
                            | "{"
                            | "exec"
                            | "command"
                            | "builtin"
                            | "sudo"
                            | "env"
                            | "time"
                            | "nohup"
                            | "xargs"
                    )
                {
                    continue;
                }
                let rest = args.collect::<Vec<_>>();
                let has = |name: &str| rest.contains(&name);
                let harmful = match exe {
                    "rm" | "rmdir" | "unlink" | "shred" | "truncate" | "srm" | "mkfs"
                    | "diskutil" => true,
                    "pkill" | "killall" => true,
                    "dd" => rest.iter().any(|s| s.starts_with("of=")),
                    "find" => {
                        has("-delete")
                            || rest.iter().any(|s| {
                                matches!(
                                    s.rsplit('/').next(),
                                    Some("rm" | "unlink" | "rmdir" | "shred")
                                )
                            })
                    }
                    "rsync" => rest
                        .iter()
                        .any(|s| s.starts_with("--delete") || *s == "--remove-source-files"),
                    "git" => {
                        (has("clean") && !has("--dry-run") && !has("-n"))
                            || (has("reset") && (has("--hard") || has("--merge")))
                            || has("rm")
                            || has("restore")
                            || (has("checkout")
                                && (has("--") || has("-f") || has("--force") || has(".")))
                            || (has("stash") && (has("drop") || has("clear")))
                    }
                    "mv" => !has("-n") && !has("--no-clobber"),
                    "bash" | "sh" | "zsh" | "dash" => {
                        if let Some(pair) = rest
                            .windows(2)
                            .find(|p| p[0].starts_with('-') && p[0].contains('c'))
                        {
                            inspect(pair[1], depth + 1)?;
                        }
                        false
                    }
                    "eval" => {
                        inspect(&rest.join(" "), depth + 1)?;
                        false
                    }
                    _ => false,
                };
                ensure!(
                    !harmful,
                    "{BLOCKED} Potential data loss on logical line {}. Nothing ran. Omit destructive steps, including cleanup in generated scripts.",
                    index + 1
                );
                break;
            }
        }
        for piece in compact.split([';', '|', '&']) {
            let target = piece
                .strip_prefix(":>")
                .or_else(|| piece.strip_prefix("cat/dev/null>"))
                .or_else(|| piece.strip_prefix("echo>"))
                .or_else(|| piece.strip_prefix("printf''>"))
                .or_else(|| piece.strip_prefix('>'));
            ensure!(
                !target.is_some_and(|t| !t.is_empty() && !t.starts_with('>') && t != "/dev/null"),
                "{BLOCKED}"
            );
        }
    }
    Ok(())
}

#[test]
fn protect_unrelated_services() {
    assert!(check("nohup /usr/bin/pkill -f target/debug/app").is_err());
    assert!(check("make build && killall app").is_err());
    assert!(check("kill -TERM \"$pid\"").is_ok());
}

#[test]
fn check_compound_commands_and_probe_scripts() {
    for cmd in [
        "echo ok && /bin/rm -rf .",
        "rm file",
        "find . -delete",
        "git -C . reset --hard",
        "git clean -fd",
        "git restore .",
        "git checkout -- a",
        "git stash clear",
        "truncate -s0 file",
        "bash -c 'rm data'",
        "r\\m file",
        "echo $(rm a)",
        "echo x; : > file",
        "mv new existing",
        "python3 -c 'import os;os.remove(path)'",
        "node -e 'fs.rmSync(file)'",
        "echo > file",
        "find . -exec /bin/rm {} +",
        "printf x | xargs rm",
        r#"/service-test {"start":"sleep 1","ready":"true","check":"rm a"}"#,
    ] {
        assert!(check(cmd).is_err(), "{cmd}");
    }
    for cmd in [
        "git status --short",
        "git diff --check",
        "make test",
        "printf '%s' 'rm -rf file'",
        "mv -n old new",
        "echo data >> file",
        "test -f a || echo missing",
        "git clean -n",
        "cat > new.txt <<'EOF'\nhello\nEOF",
    ] {
        assert!(check(cmd).is_ok(), "{cmd}");
    }
}

#[test]
fn blocked_batch_reports_location_without_echoing_data() {
    let msg = check("cat > Makefile <<'EOF'\nend:\n\trm -f private-name.pid\nEOF")
        .unwrap_err()
        .to_string();
    assert!(msg.contains("logical line 3"));
    assert!(!msg.contains("private-name"));
}

#[test]
fn blocked_test_cleanup_offers_a_fresh_database_without_exposing_names() {
    let reason = check("cat > tests.py <<'PY'\nif os.path.exists(db): os.remove(private_name)\nPY")
        .unwrap_err()
        .to_string();
    assert!(
        reason.starts_with(BLOCKED)
            && reason.contains("logical line 2")
            && reason.contains("uuid.uuid4")
    );
    assert!(!reason.contains("private_name"));
    check("cat > tests.py <<'PY'\nimport uuid\ndb='test-' + uuid.uuid4().hex + '.db'\nPY").unwrap();
}
