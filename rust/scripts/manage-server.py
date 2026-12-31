"""Manage only the Supervisor instance belonging to this checkout."""

import argparse
import fcntl
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
STATE = ROOT / ".supercode"
RUN = STATE / "run"
VENV = STATE / "supervisor-venv"
CONFIG = ROOT / "supervisord.conf"


def work_dir():
    # Never source a shell script or forward unrelated .env entries.
    path = ROOT / ".env"
    if path.is_file():
        for line in path.read_text().splitlines():
            match = re.match(r"^\s*(?:export\s+)?SUPERCODE_WORK\s*=(.*)$", line)
            if match:
                parts = shlex.split(match[1], comments=True)
                if len(parts) == 1 and parts[0]:
                    value = parts[0].replace("${HOME}", str(Path.home()))
                    if value == "$HOME" or value.startswith("$HOME/"):
                        value = str(Path.home()) + value[5:]
                    folder = (ROOT / Path(value).expanduser()).resolve()
                    if folder.is_dir():
                        return str(folder)
                break
    raise SystemExit(
        "Set SUPERCODE_WORK in the repository .env to an existing directory."
    )


def control(*args):
    return subprocess.run(
        [VENV / "bin/supervisorctl", "-c", CONFIG, *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )


def shutdown():
    result = control("shutdown")
    if result.returncode:
        raise SystemExit(result.stdout)
    for _ in range(200):
        if (
            not (RUN / "supervisord.pid").exists()
            and not (RUN / "control.sock").exists()
        ):
            return
        time.sleep(0.1)
    raise SystemExit("Shutdown timed out. Check .supercode/run/supervisor.log")


def print_tailscale_urls():
    # Supervisor appends multiple server runs to the same log.
    try:
        log = (RUN / "server.log").read_text(errors="replace")
    except OSError:
        return
    _, banner, startup = log.rpartition("SUPERCODE • https://")
    if banner:
        for line in startup.splitlines()[1:3]:
            if not line.startswith(("Tailscale HTTPS: https://", "Tailscale IP: https://")):
                break
            print(line)


def manage(action):
    os.environ["SUPERCODE_WORK"] = str(ROOT)
    if (RUN / "control.sock").exists() and control("pid").returncode == 0:
        if action == "stop":
            shutdown()
            print("Supercode stopped.")
            return
        if control("status", "supercode").returncode == 0:
            print("Supercode already running. Use make stop before restarting.")
            print_tailscale_urls()
            return
        shutdown()
    elif action == "stop":
        print("Supercode is not running under this checkout’s Supervisor.")
        return

    os.environ["SUPERCODE_WORK"] = work_dir()
    daemon = VENV / "bin/supervisord"
    if not daemon.exists():
        subprocess.run([sys.executable, "-m", "venv", VENV], check=True)
        subprocess.run(
            [VENV / "bin/python", "-m", "pip", "install", "supervisor==4.3.0"],
            check=True,
        )
    subprocess.run([daemon, "-c", CONFIG], check=True)
    result = control("start", "supercode")
    if result.returncode:
        shutdown()
        raise SystemExit(
            "Supercode failed to start. Check .supercode/run/server.log and the server port."
        )
    print("Supercode started. Log: .supercode/run/server.log")
    print_tailscale_urls()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["start", "stop"])
    args = parser.parse_args()
    os.umask(0o077)
    RUN.mkdir(parents=True, exist_ok=True)
    with (RUN / "manage.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        manage(args.action)
