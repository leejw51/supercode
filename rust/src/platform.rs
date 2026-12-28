// Files under the user's profile inherit its ACL on Windows.
use std::{fs, io, path::Path, process::Command};

pub fn private_dir(path: &Path) -> io::Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.recursive(true).create(path)
}

pub fn append(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(nix::libc::O_NOFOLLOW);
    }
    let file = options.create(true).append(true).open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub fn lock(dir: &Path) -> io::Result<fs::File> {
    #[cfg(unix)]
    let file = fs::File::open(dir)?;
    #[cfg(windows)]
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".lock"))?;
    file.lock()?;
    Ok(file)
}

pub fn bash() -> Command {
    #[cfg(unix)]
    {
        Command::new("bash")
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let exe = std::env::var_os("SUPERCODE_BASH")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("ProgramFiles")
                    .map(|root| std::path::PathBuf::from(root).join("Git/bin/bash.exe"))
                    .filter(|p| p.is_file())
            })
            .unwrap_or_else(|| "bash.exe".into());
        let mut cmd = Command::new(exe);
        cmd.creation_flags(0x08000000);
        cmd
    }
}

// Model-generated scripts have a separate execution path from explicit ! commands.
pub fn agent_bash(cwd: &str, scratch: &Path) -> io::Result<Command> {
    scoped_bash(cwd, scratch, None, None)
}

pub(crate) fn scoped_bash(
    cwd: &str,
    scratch: &Path,
    extra: Option<&str>,
    browser: Option<crate::probe::BrowserGrant>,
) -> io::Result<Command> {
    if let Some(path) = extra {
        crate::access::validate_local(Path::new(path), Path::new(cwd)).map_err(io::Error::other)?;
    }
    let offline = std::env::var("SUPERCODE_AGENT_NETWORK").ok();
    if !matches!(offline.as_deref(), None | Some("allow" | "deny")) {
        return Err(io::Error::other(
            "SUPERCODE_AGENT_NETWORK must be allow or deny",
        ));
    }
    let root = Path::new(cwd).canonicalize()?;
    if root.parent().is_none()
        || !root.is_dir()
        || std::env::home_dir()
            .and_then(|p| p.canonicalize().ok())
            .as_ref()
            == Some(&root)
    {
        return Err(io::Error::other(
            "Select a project directory, not the filesystem root or home",
        ));
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        let rustup = std::env::var_os("RUSTUP_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::home_dir().map(|p| p.join(".rustup")))
            .unwrap_or_else(|| scratch.to_owned());
        for (name, path) in [
            ("WORK", root),
            ("TMP", scratch.canonicalize()?),
            ("RUST", rustup.clone()),
        ] {
            cmd.arg("-D").arg(format!("{name}={}", path.display()));
        }
        let mut profile = include_str!("agent.sb").to_owned();
        if offline.as_deref() == Some("deny") {
            profile.push_str("\n(deny network*)");
        }
        if let Some(path) = extra {
            cmd.arg("-D").arg(format!("EXTRA={path}"));
            profile.push_str(include_str!("extra.sb"));
        }
        if let Some(grant) = &browser {
            cmd.arg("-D")
                .arg(format!("PLAYWRIGHT={}", grant.path().display()));
            profile.push_str("\n(allow file-read-data (subpath (param \"PLAYWRIGHT\")))");
        }
        cmd.arg("-p")
            .arg(profile)
            .args(["/bin/bash", "--noprofile", "--norc"]);
        let path = std::env::var_os("PATH").unwrap_or_default();
        cmd.env_clear()
            .env("PATH", path)
            .env("HOME", scratch)
            .env("TMPDIR", scratch)
            .env("RUSTUP_HOME", rustup)
            .env("LANG", "en_US.UTF-8");
        // Use the toolchain directly. xcrun writes caches outside TMPDIR.
        for (bin, sdk) in [
            (
                "/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin",
                "/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk",
            ),
            (
                "/Library/Developer/CommandLineTools/usr/bin",
                "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
            ),
        ] {
            if Path::new(bin).join("cc").exists() && Path::new(sdk).exists() {
                cmd.env(
                    "PATH",
                    format!(
                        "{bin}:/Applications/Xcode.app/Contents/Developer/usr/bin:{}",
                        std::env::var("PATH").unwrap_or_default()
                    ),
                )
                .env("SDKROOT", sdk);
                break;
            }
        }
        cmd
    };
    #[cfg(target_os = "linux")]
    let mut cmd = {
        // No fallback to an unrestricted shell if namespaces are unavailable.
        let mut cmd = Command::new("/usr/bin/bwrap");
        cmd.env_clear().args(["--die-with-parent", "--unshare-all"]);
        if offline.as_deref() != Some("deny") {
            cmd.arg("--share-net");
        }
        for dir in [
            "/usr",
            "/bin",
            "/lib",
            "/lib64",
            "/etc/alternatives",
            "/etc/ssl/certs",
            "/etc/resolv.conf",
            "/etc/hosts",
            "/etc/ld.so.cache",
        ] {
            if Path::new(dir).exists() {
                cmd.args(["--ro-bind", dir, dir]);
            }
        }
        cmd.args([
            "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--bind",
        ])
        .arg(&root)
        .arg(&root)
        .arg("--bind")
        .arg(scratch)
        .arg(scratch);
        if let Some(path) = extra {
            cmd.args(["--bind", path, path]);
        }
        if let Some(grant) = &browser {
            cmd.arg("--ro-bind").arg(grant.path()).arg(grant.path());
        }
        cmd.arg("--chdir")
            .arg(&root)
            .args(["--", "/bin/bash", "--noprofile", "--norc"])
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", scratch)
            .env("TMPDIR", scratch)
            .env("LANG", "C.UTF-8");
        cmd
    };
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let mut cmd = unsupported_sandbox(scratch)?;
    if let Some(grant) = browser {
        cmd.env("PLAYWRIGHT_BROWSERS_PATH", grant.path());
    }
    cmd.env(
        "GIT_CEILING_DIRECTORIES",
        Path::new(cwd).parent().unwrap_or(Path::new(cwd)),
    )
    .env_remove("BASH_ENV")
    .env_remove("ENV");
    Ok(cmd)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn unsupported_sandbox(_: &Path) -> io::Result<Command> {
    Err(io::Error::other(
        "Workspace isolation unavailable. Refusing autonomous shell.",
    ))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn sandbox_permits_system_trust_bundle_only() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let work = dir.path().join("app");
    fs::create_dir(&work)?;
    fs::write(dir.path().join("outside"), "private")?;
    let result = agent_bash(work.to_str().unwrap(), &work)?
        .current_dir(&work)
        .args([
            "-c",
            "grep -q 'BEGIN CERTIFICATE' /etc/ssl/cert.pem && ! cat ../outside",
        ])
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}
