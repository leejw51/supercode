#![cfg(unix)]
use std::process::Command;
#[test]
fn follows_detached_output_after_launcher_exits() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_supercode"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", home.path())
            .current_dir(home.path())
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&["background", "--local", "!sleep 0.3; printf late-result"]);
    assert!(result.status.success(), "{:?}", result.stderr);
    let id = std::str::from_utf8(&result.stdout).unwrap().trim();
    let output = run(&["follow", id]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("late-result"),
        "{output:?}"
    );
    assert_eq!(output.stdout, run(&["follow", id]).stdout);
    assert!(!run(&["follow", "../other"]).status.success());
}
