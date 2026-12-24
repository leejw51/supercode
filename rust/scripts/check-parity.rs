// Offline roadmap check. No dependency on a provider or on a Git remote.
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    process::Command,
};

const PLAN: &str = include_str!("../../docs/features.md");
const ROOTS: [&str; 9] = [
    "core/src",
    "core/src/session",
    "core/src/tool/plugin",
    "core/src/plugin",
    "server/src/handlers",
    "cli/src/commands/handlers",
    "desktop/features",
    "desktop/plugins",
    "tui/src/feature-plugins",
];

fn main() {
    let mut args = env::args().skip(1);
    let repo = args.next().expect("provide the reference checkout path");
    let project = env::var("REFERENCE_NAME").unwrap_or_else(|_| {
        std::path::Path::new(&repo)
            .canonicalize()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    });
    let revision = args
        .next()
        .unwrap_or_else(|| PLAN.split('`').nth(1).unwrap().to_owned());
    assert!(!revision.starts_with('-') && !revision.contains(':'));
    let ids: BTreeSet<_> = PLAN
        .lines()
        .filter_map(|line| line.strip_prefix("| ")?.split_once(" | ").map(|p| p.0))
        .filter(|id| id.len() == 2 && id.as_bytes()[1].is_ascii_digit())
        .collect();
    let mut owners = BTreeMap::new();
    let inventory = PLAN
        .split("```text\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    for line in inventory.lines() {
        let mut fields = line.split_whitespace();
        let root = fields.next().unwrap();
        let id = fields.next().unwrap();
        assert!(
            ROOTS.contains(&root) && ids.contains(id),
            "Unknown row {line}"
        );
        for entry in fields {
            let entry = entry.replace("@project", &project);
            assert!(
                owners.insert(format!("{root}/{entry}"), id).is_none(),
                "Duplicate {root}/{entry}"
            );
        }
    }
    let mut actual = BTreeSet::new();
    for root in ROOTS {
        let output = Command::new("git")
            .env("GIT_NO_LAZY_FETCH", "1")
            .args([
                "-C",
                &repo,
                "ls-tree",
                "--name-only",
                &format!("{revision}:packages/{root}"),
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for name in String::from_utf8(output.stdout).unwrap().lines() {
            let stem = name
                .strip_suffix(".ts")
                .or_else(|| name.strip_suffix(".tsx"))
                .unwrap_or(name);
            // Exclude the upstream-only handler outside the product scope.
            if (root, stem) == ("cli/src/commands/handlers", "acp") {
                continue;
            }
            actual.insert(format!("{root}/{stem}"));
        }
    }
    let mapped = owners.keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(
        ids,
        owners.values().copied().collect(),
        "Row without source coverage"
    );
    if actual != mapped {
        for name in actual.difference(&mapped) {
            eprintln!("Unmapped {name}");
        }
        for name in mapped.difference(&actual) {
            eprintln!("Stale {name}");
        }
        std::process::exit(1);
    }
    println!(
        "{} module names covered across {} roots, {} plan rows",
        actual.len(),
        ROOTS.len(),
        ids.len()
    );
}
