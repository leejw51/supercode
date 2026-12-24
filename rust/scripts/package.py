"""Build native portable archives. Only allow-listed files enter the release."""

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

root = Path(__file__).resolve().parents[1]
os.chdir(root)
target = next(
    line.split()[1]
    for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
    if line.startswith("host: ")
)
arch = {"aarch64": "arm64", "x86_64": "x86_64"}.get(target.split("-")[0])
if not arch or not ("windows" in target or "linux" in target):
    raise SystemExit("Expected a Windows or Linux x86_64 or ARM64 host")
platform = ("windows-" if os.name == "nt" else "linux-") + arch
windows = os.name == "nt"
suffix = ".exe" if windows else ""
dist = root / "dist"
dist.mkdir(exist_ok=True)
if sys.argv[1:] and sys.argv[1:] != [target, platform]:
    raise SystemExit("Choose a native runner matching the target")


def build(directory, name):
    subprocess.run(
        ["cargo", "build", "--release", "--locked"], cwd=directory, check=True
    )
    return directory / "target" / "release" / (name + suffix)


cli = build(root, "supercode")
sidecars = root / "desktop/binaries"
sidecars.mkdir(exist_ok=True)
shutil.copy2(cli, sidecars / f"supercode-{target}{suffix}")
desktop = build(root / "desktop", "supercode-desktop")


def archive(name, executables):
    files = {exe.name: exe for exe in executables}
    files.update({"LICENSE": root / "LICENSE", "README.md": root.parent / "README.md"})
    for notice in [
        *Path("web/fonts").glob("*.txt"),
        *Path("web").glob("*LICENSE*.txt"),
    ]:
        files["notices/" + notice.name] = notice
    path_out = dist / (f"{name}-{platform}" + (".zip" if windows else ".tar.gz"))
    if windows:
        with zipfile.ZipFile(path_out, "w", zipfile.ZIP_DEFLATED) as z:
            for path, source in files.items():
                z.write(source, f"{name}/{path}")
    else:
        with tarfile.open(path_out, "w:gz") as z:
            for path, source in files.items():
                z.add(source, f"{name}/{path}", recursive=False)

    return path_out


if sys.argv[1:]:
    # Launch the actual desktop app and confirm the webview fetched its session.
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, HOME=tmp, USERPROFILE=tmp, SUPERCODE_BIND="0.0.0.0:8743")
        for key in list(env):
            if key.endswith("_API_KEY") or key.startswith("GITHUB_"):
                del env[key]
        subprocess.run([cli, "--version"], env=env, check=True)
        import json
        import time

        events = Path(tmp) / ".supercode/logs/events.jsonl"
        process = subprocess.Popen([desktop], env=env, cwd=tmp)
        try:
            for _ in range(300):
                if process.poll() is not None:
                    raise SystemExit("App exited during startup")
                if events.exists():
                    records = events.read_text(encoding="utf8").split("\n")[:-1]
                    if any(
                        r["event"] == "state" and r["status"] == 200
                        for r in (json.loads(line)["fields"] for line in records)
                    ):
                        print("Desktop loaded its own backend")
                        break
                time.sleep(0.2)
            else:
                raise SystemExit("Desktop could not load its session")
        finally:
            process.terminate()
            process.wait(timeout=10)
            time.sleep(2)

archives = [archive("Supercode", [desktop, cli]), archive("supercode-cli", [cli])]
(dist / "SHA256SUMS").write_text(
    "".join(
        f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in archives
    ),
    encoding="ascii",
    newline="\n",
)
