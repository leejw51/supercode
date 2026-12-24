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
    let offline = std::env::var("SUPERCODE_AGENT_NETWORK").ok();
    if !matches!(offline.as_deref(), None | Some("allow" | "deny")) {
        return Err(io::Error::other(
            "SUPERCODE_AGENT_NETWORK must be allow or deny",
        ));
    }
    #[cfg(not(target_os = "macos"))]
    if offline.as_deref() == Some("deny") {
        return Err(io::Error::other(
            "Network isolation unavailable. Refusing agent command.",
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
            ("WORK", Path::new(cwd).canonicalize()?),
            ("TMP", scratch.canonicalize()?),
            ("RUST", rustup.clone()),
        ] {
            cmd.arg("-D").arg(format!("{name}={}", path.display()));
        }
        cmd.args([
            "-p",
            if offline.as_deref() == Some("deny") {
                concat!(include_str!("agent.sb"), "\n(deny network*)\n")
            } else {
                include_str!("agent.sb")
            },
            "/bin/bash",
            "--noprofile",
            "--norc",
        ]);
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
    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let _ = scratch;
        bash()
    };
    cmd.env(
        "GIT_CEILING_DIRECTORIES",
        Path::new(cwd).parent().unwrap_or(Path::new(cwd)),
    )
    .env_remove("BASH_ENV")
    .env_remove("ENV");
    Ok(cmd)
}
