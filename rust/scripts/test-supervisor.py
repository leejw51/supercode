"""Exercise start/stop with a prebuilt server, temporary HOME and private loopback port."""

import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile

repo = Path(__file__).resolve().parents[2]
with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
    root = Path(tmp).resolve()
    home = root / "home"
    work = home / "test project"
    work.mkdir(parents=True)
    (root / "rust/scripts").mkdir(parents=True)
    (root / ".supercode").mkdir()
    for name in ("Makefile", "supervisord.conf", "rust/scripts/manage-server.py"):
        shutil.copy(repo / name, root / name)
    # CI prebuilds the debug binary. Expose it only at the expected release path.
    (root / "rust/Makefile").write_text("release:\n\ttest -x target/release/supercode\n")
    binary = root / "rust/target/release/supercode"
    binary.parent.mkdir(parents=True)
    binary.symlink_to(repo / "rust/target/debug/supercode")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        addr = "127.0.0.1:" + str(sock.getsockname()[1])
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(home),
        SUPERCODE_BIND=addr,
        SUPERCODE_ADVISOR="off",
        CI="true",
    )

    def make(action, ok=True):
        result = subprocess.run(["make", action], cwd=root, env=env, timeout=60)
        assert (result.returncode == 0) == ok

    dotenv = root / ".env"
    dotenv.write_text("SUPERCODE_WORK=missing\n")
    make("start", False)
    dotenv.write_text(
        'OTHER=$(touch unsafe)\nexport SUPERCODE_WORK="$HOME/test project" # test\n'
    )
    try:
        make("start")
        pid = root / ".supercode/run/supervisord.pid"
        original = pid.read_text()
        make("start")
        assert original == pid.read_text()
        assert not (root / "unsafe").exists()
        result = subprocess.check_output(
            [binary, "client", "--url", "https://" + addr, "pwd"],
            cwd=root,
            env=env,
            text=True,
            timeout=10,
        )
        assert str(work) in result.splitlines(), result
        dotenv.unlink()
    finally:
        make("stop")
    make("stop")
    assert not pid.exists()
    with socket.socket() as sock:
        assert sock.connect_ex(("127.0.0.1", int(addr.split(":")[1]))) != 0
    print("PASS supervised working directory, duplicate start and graceful stop")
