//! Execution intent and launcher discovery shared by every workspace.
use serde_json::Value;
pub(crate) fn test_command(cmd: &str) -> bool {
    cmd.split([';', '&', '|', '\n']).any(|line| {
        let words = line.split_whitespace().collect::<Vec<_>>();
        matches!(
            words.as_slice(),
            [
                "cargo" | "make" | "npm" | "pnpm" | "yarn" | "go",
                "test",
                ..
            ] | ["npm" | "pnpm", "run", "test", ..]
                | ["pytest" | "./checks", ..]
                | ["python" | "python3", "-m", "pytest" | "unittest", ..]
        ) || (words.first() == Some(&"rustc") && words.contains(&"--test"))
    })
}

// Only remember a standalone compiler invocation when the executed file
// matches the build output. Never replay the compiler command from history.
pub(crate) fn example_launcher(cmd: &str) -> Option<&str> {
    let words: Vec<_> = cmd.split_whitespace().collect();
    match words.as_slice() {
        ["cargo", "run"] | ["cargo", "run", "--quiet" | "-q"] => Some("cargo run"),
        ["make", "run"] => Some("make run"),
        ["rustc", args @ .., "&&", program] => {
            let src = args.iter().find_map(|word| word.strip_suffix(".rs"))?;
            let name = args
                .windows(2)
                .find(|pair| pair[0] == "-o")
                .map_or(src, |pair| pair[1]);
            (program.strip_prefix("./") == Some(name)
                && !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                && !args
                    .iter()
                    .any(|arg| matches!(*arg, "--test" | "||" | "&&")))
            .then_some(*program)
        }
        _ => None,
    }
}

// A bare rerun is not a new project selection. In particular, an earlier
// mistaken "make run" must not replace the program the user was working on.
fn recent_target(mut items: &[Value]) -> Option<String> {
    while !items.is_empty() {
        let start = items.iter().rposition(|v| v["role"] == "user").unwrap_or(0);
        let turn = &items[start..];
        items = &items[..start];
        let request = crate::task::text(&turn[0]);
        if turn[0]["role"] == "user"
            && run_only(&request)
            && !request.trim().eq_ignore_ascii_case("make")
        {
            continue;
        }
        let mut results = std::collections::HashMap::new();
        for item in turn.iter().rev() {
            let Some(id) = item["call_id"].as_str() else {
                continue;
            };
            if item["type"] == "function_call_output" {
                results.insert(id, item["output"].as_str()?.starts_with("exit status: 0\n"));
                continue;
            }
            if item["type"] != "function_call" || item["name"].as_str().is_some_and(|s| s != "bash")
            {
                continue;
            }
            let args: Value = serde_json::from_str(item["arguments"].as_str()?).ok()?;
            if args["phase"] == "inspect" {
                continue;
            }
            if results.get(id) != Some(&true) {
                return None;
            }
            let cmd = args["command"].as_str()?.trim();
            if args["phase"] == "edit" {
                // A single edited source can identify the target even before verification.
                let mut files = cmd
                    .lines()
                    .next()?
                    .split_whitespace()
                    .map(|s| s.trim_matches(['>', '"', '\'', ';']))
                    .filter(|s| {
                        matches!(
                            s.rsplit_once('.').map(|p| p.1),
                            Some("rs" | "py" | "js" | "mjs" | "cjs" | "sh" | "rb" | "lua")
                        )
                    });
                let file = files.next()?;
                return files.next().is_none().then(|| file.to_owned());
            }
            if let Some(program) = example_launcher(cmd) {
                return Some(program.to_owned());
            }
            // Extract only the entry point, never the old shell script, arguments,
            // temporary output directory or test harness.
            for line in cmd.lines().rev() {
                let mut words = line.split_whitespace();
                if words.next() == Some("rustc")
                    && !test_command(line)
                    && let Some(file) = words.find(|s| s.ends_with(".rs"))
                {
                    return Some(file.trim_start_matches("./").to_owned());
                }
            }
            if !test_command(cmd) {
                return Some(cmd.to_owned());
            }
        }
    }
    None
}

pub(crate) fn recent_launcher(items: &[Value], choices: &str) -> Option<String> {
    if choices.is_empty() {
        return None;
    }
    let target = recent_target(items)?;
    // Only replay an exact, independently discovered launcher in this workspace.
    let offered = |cmd: &str| choices.lines().find(|line| *line == cmd).map(str::to_owned);
    if let Some(stem) = target.strip_suffix(".rs") {
        return offered(&format!(
            "rustc --edition=2021 {target} -o {stem} && ./{stem}"
        ))
        .or_else(|| offered(&format!("./{stem}")));
    }
    offered(&target).or_else(|| {
        choices
            .lines()
            .find(|cmd| {
                matches!(cmd.split_once(' '),
                    Some(("python3" | "node" | "bash" | "ruby" | "lua", file)) if file == target
                )
            })
            .map(str::to_owned)
    })
}

// Route bare run requests to every selected node. Each agent picks its own launcher.
pub(crate) fn run_only(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "run"
            | "make"
            | "run all"
            | "run each project"
            | "run each projects"
            | "run all projects"
            | "실행"
            | "실행해"
            | "실행해줘"
            | "모두 실행"
            | "전체 실행"
    )
}

// Discover launchers without running a build or printing a directory
// listing in the terminal. Only a selected launch is sent as a tool call.
pub(crate) const LAUNCHERS: &str = r#"if [ -f Cargo.toml ]; then echo 'cargo run'; echo 'cargo run --quiet'; fi
for f in GNUmakefile makefile Makefile; do
  if [ -f "$f" ]; then
    if grep -Eq '^run[[:space:]]*:' "$f"; then echo 'make run'
    elif grep -Eq '^start[[:space:]]*:' "$f"; then echo 'make start'
    fi
    break
  fi
done
if [ -f package.json ]; then
  for name in start dev; do
    if grep -Eq "\"$name\"[[:space:]]*:" package.json; then echo "npm run $name"; fi
  done
fi
if [ -f go.mod ]; then echo 'go run .'; fi
for f in *; do
  [ -f "$f" ] && [ ! -L "$f" ] || continue
  case "$f" in -*|*[!a-zA-Z0-9_.-]*|test*|*_test|*_tests|*_test.*|*_tests.*|checks|*.test.*|*-tests|*-test) continue;; esac
  if [ -x "$f" ] && ! { [ -f "$f.rs" ] && [ "$f.rs" -nt "$f" ]; }; then echo "./$f"; fi
  case "$f" in
    *.py) echo "python3 $f";;
    *.js|*.mjs|*.cjs) echo "node $f";;
    *.sh) echo "bash $f";;
    *.rb) echo "ruby $f";;
    *.lua) echo "lua $f";;
    *.rs)
      if [ ! -e "${f%.rs}" ] && [ ! -L "${f%.rs}" ] &&
         grep -Eq '^[[:space:]]*((pub|async|unsafe)[[:space:]]+)*fn[[:space:]]+main[[:space:]]*\(' "$f"; then
        echo "rustc --edition=2021 $f -o ${f%.rs} && ./${f%.rs}"
      fi;;
  esac
done
true"#;
