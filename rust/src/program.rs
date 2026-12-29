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

pub(crate) fn recent_launcher(items: &[Value], choices: &str) -> Option<String> {
    let result = items.last()?;
    if result["type"] != "function_call_output"
        || !result["output"].as_str()?.starts_with("exit status: 0\n")
    {
        return None;
    }
    let call = items
        .iter()
        .rev()
        .find(|item| item["type"] == "function_call" && item["call_id"] == result["call_id"])?;
    let args: Value = serde_json::from_str(call["arguments"].as_str()?).ok()?;
    let cmd = args["command"].as_str()?.trim();
    let candidate = example_launcher(cmd).unwrap_or(cmd);
    // Select only an executable independently discovered in this project.
    choices
        .lines()
        .find(|line| line.starts_with("./") && *line == candidate)
        .map(str::to_owned)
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
make_launch=
for f in GNUmakefile makefile Makefile; do
  if [ -f "$f" ]; then
    if grep -Eq '^run[[:space:]]*:' "$f"; then make_launch=run; echo 'make run'
    elif grep -Eq '^start[[:space:]]*:' "$f"; then make_launch=start; echo 'make start'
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
  if [ -x "$f" ]; then echo "./$f"; fi
  case "$f" in
    *.py) echo "python3 $f";;
    *.js|*.mjs|*.cjs) echo "node $f";;
    *.sh) echo "bash $f";;
    *.rb) echo "ruby $f";;
    *.lua) echo "lua $f";;
    *.rs)
      if [ -z "$make_launch" ] && [ ! -f Cargo.toml ] && [ ! -e "${f%.rs}" ] && [ ! -L "${f%.rs}" ] &&
         grep -Eq '^[[:space:]]*((pub|async|unsafe)[[:space:]]+)*fn[[:space:]]+main[[:space:]]*\(' "$f"; then
        echo "rustc --edition=2021 $f -o ${f%.rs} && ./${f%.rs}"
      fi;;
  esac
done
true"#;
