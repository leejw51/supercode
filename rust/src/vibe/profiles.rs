// Explicit workspace guidance follows the same selection syntax as local Bash.
// Only validated filenames reach the fixed reader, never the task text.
use super::{PROJECT_GUIDANCE, quote};
use anyhow::{Result, ensure};
pub(crate) fn read_command(prompt: &str) -> Result<Option<String>> {
    let Some((bucket, name)) = crate::project::profile(prompt)? else {
        return Ok(None);
    };
    if bucket == "scope" {
        let mut cmd = String::new();
        for part in std::path::Path::new(name).components() {
            let part = part.as_os_str().to_str().unwrap();
            ensure!(
                part.chars()
                    .all(|c| c.is_alphanumeric() || "-_.".contains(c)),
                "Invalid SSH scope component"
            );
            cmd.push_str(&format!("d={}\n[ -d \"$d\" ] && [ ! -L \"$d\" ] && builtin cd -P -- \"./$d\" || exit 1\n(\n{PROJECT_GUIDANCE}\n) || exit 1\nprintf '\\n'\n",quote(part)));
        }
        ensure!(cmd.len() <= 30000, "SSH scope too deep");
        return Ok(Some(cmd));
    }
    let (roots, sub, file) = if bucket == "skills" {
        (
            ".agents .supercode",
            format!("skills/{name}"),
            "SKILL.md".to_string(),
        )
    } else {
        (".supercode", bucket.to_owned(), format!("{name}.md"))
    };
    Ok(Some(format!(
        r#"for base in {roots}; do
  dir="$base/{sub}"
  f="$dir/{file}"
  [ ! -L "$base" ] && [ ! -L "$base/{bucket}" ] && [ ! -L "$dir" ] || continue
  [ ! -L "$f" ] && [ -f "$f" ] && [ "$(find "$f" -type f -links 1 -print)" = "$f" ] || continue
  LC_ALL=C head -c 32768 "$f"
  exit $?
done
exit 1"#
    )))
}

#[cfg(all(test, unix))]
#[test]
fn reads_only_named_profiles_and_rejects_links() -> Result<()> {
    use std::fs;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir_all(root.join(".agents/skills/check"))?;
    fs::write(root.join(".agents/skills/check/SKILL.md"), "run the tests")?;
    fs::create_dir_all(root.join("src/lib"))?;
    fs::write(root.join("src/AGENTS.md"), "parent")?;
    fs::write(root.join("src/lib/AGENTS.md"), "child")?;
    let get = |prompt: &str| -> Result<String> {
        let cmd = read_command(prompt)?.unwrap();
        crate::safety::check(&cmd)?;
        let out = std::process::Command::new("/bin/bash")
            .args(["-c", &cmd])
            .current_dir(root)
            .output()?;
        ensure!(out.status.success(), "blocked");
        Ok(String::from_utf8(out.stdout)?)
    };
    assert_eq!(get("/skill check inspect")?, "run the tests");
    assert_eq!(get("/scope src/lib fix")?, "parent\nchild\n");
    assert!(get("/scope ../unsafe fix").is_err());
    assert!(get("/agent bad;name fix").is_err());
    std::os::unix::fs::symlink(root.join("src"), root.join("linked"))?;
    assert!(get("/scope linked/lib fix").is_err());
    fs::rename(root.join(".agents"), root.join("original"))?;
    std::os::unix::fs::symlink(root.join("original"), root.join(".agents"))?;
    assert!(get("/skill check inspect").is_err());
    Ok(())
}
