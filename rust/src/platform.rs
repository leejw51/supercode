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
