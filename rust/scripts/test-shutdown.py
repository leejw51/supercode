"""Exercise Ctrl+C and Ctrl+Z without touching the user's session or clipboard."""

import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import tempfile
import termios
import time

binary = Path("target/debug/supercode").resolve()


def controlling_pty():
    os.setsid()
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def prompt(args, key, active=False):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 32, 95, 0, 0))
    before = termios.tcgetattr(slave)
    proc = subprocess.Popen(
        [binary, *args],
        stdin=slave,
        stdout=slave if args else subprocess.PIPE,
        stderr=slave,
        preexec_fn=controlling_pty if active else None,
    )
    try:
        data = b""
        end = time.monotonic() + 5
        while b"Ctrl+V" not in data and time.monotonic() < end:
            if select.select([master], [], [], 0.1)[0]:
                chunk = os.read(master, 65536)
                if b"\x1b[6n" in chunk:
                    os.write(master, b"\x1b[8;1R")
                data += chunk
        assert b"Ctrl+V" in data, data[-200:]
        if not args and not active:
            os.write(master, b"!echo ac\x1b[D")
            remote = subprocess.check_output(
                [binary, "client", "!echo remote"], timeout=5
            )
            assert remote.strip() == b"remote"
            os.write(master, b"b\r")
            # Drain redraws while awaiting stdout. A small PTY buffer can fill
            # before the submitted command starts on a hosted runner.
            data = b""
            output = b""
            end = time.monotonic() + 10
            while time.monotonic() < end and (
                b"\n" not in output or b"Ctrl+V" not in data
            ):
                ready, _, _ = select.select([proc.stdout, master], [], [], 0.1)
                if proc.stdout in ready:
                    output += os.read(proc.stdout.fileno(), 4096)
                    assert output and proc.poll() is None, "interactive server exited"
                if master in ready:
                    chunk = os.read(master, 65536)
                    if b"\x1b[6n" in data[-3:] + chunk:
                        os.write(master, b"\x1b[8;1R")
                    data += chunk
            assert output.rstrip(b"\n") == b"abc", (
                "unexpected output from local command"
            )
            assert b"Ctrl+V" in data, "interactive prompt did not return"
        if active:
            # Send real keystrokes through the controlling PTY during a foreground job.
            marker = Path("active-child")
            marker.unlink(missing_ok=True)
            os.write(master, b"!echo $$ >active-child; exec sleep 30\r")
            end = time.monotonic() + 6
            while time.monotonic() < end and not (
                marker.exists() and marker.stat().st_size
            ):
                if select.select([master], [], [], 0.05)[0]:
                    os.read(master, 65536)
            child = int(marker.read_text())
            os.write(master, key)
            data = b""
            end = time.monotonic() + 6
            while time.monotonic() < end and (
                b"Cancelled" not in data
                or b"Ctrl+V" not in data.split(b"Cancelled")[-1]
            ):
                if select.select([master], [], [], 0.05)[0]:
                    chunk = os.read(master, 65536)
                    if b"\x1b[6n" in chunk:
                        os.write(master, b"\x1b[8;1R")
                    data += chunk
            assert b"Cancelled" in data and b"Ctrl+V" in data.split(b"Cancelled")[-1], (
                args,
                data[-200:],
            )
            assert proc.poll() is None
            for _ in range(150):
                try:
                    os.kill(child, 0)
                except ProcessLookupError:
                    break
                time.sleep(0.02)
            else:
                raise AssertionError(("cancelled command still running", args))
        os.write(master, b"unsent draft" + key)
        # Keep reading redraws so a full PTY cannot block terminal cleanup.
        end = time.monotonic() + 10
        while proc.poll() is None and time.monotonic() < end:
            if select.select([master], [], [], 0.05)[0]:
                data = os.read(master, 65536)
                if b"\x1b[6n" in data:
                    os.write(master, b"\x1b[8;1R")
        assert proc.wait(timeout=1) == 0
        if not active:
            assert termios.tcgetattr(slave) == before
        if not args:
            assert proc.stdout.read().strip() == b""
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


def running_command(sig):
    marker = Path("child")
    marker.unlink(missing_ok=True)
    proc = subprocess.Popen([binary, "run", "!echo $$ > child; exec sleep 30"])
    try:
        for _ in range(200):
            if marker.exists() and marker.stat().st_size:
                break
            time.sleep(0.01)
        child = int(marker.read_text())
        proc.send_signal(sig)
        assert proc.wait(timeout=3) == 0
        try:
            os.kill(child, 0)
        except ProcessLookupError:
            return
        raise AssertionError("command still running")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


with tempfile.TemporaryDirectory() as home:
    os.chdir(home)
    os.environ.update(
        HOME=home,
        TERM="xterm-256color",
        SUPERCODE_BIND="127.0.0.1:18944",
        SUPERCODE_URL="https://127.0.0.1:18944",
    )
    os.environ.pop("SUPERCODE_TLS", None)
    for key, sig in [(b"\x03", signal.SIGINT), (b"\x1a", signal.SIGTSTP)]:
        prompt([], key)
        prompt([], key, active=True)
        prompt(["run"], key)
        prompt(["run"], key, active=True)
        running_command(sig)
        server = subprocess.Popen([binary], stderr=subprocess.PIPE)
        try:
            while True:
                line = server.stderr.readline()
                assert line, "server failed to start"
                if b"TCP web" in line:
                    break
            prompt(["client"], key)
            prompt(["client"], key, active=True)
            assert server.poll() is None
            server.send_signal(sig)
            assert server.wait(timeout=4) == 0
        finally:
            if server.poll() is None:
                server.kill()
                server.wait()
        print(sig.name, "passed for standalone, running Bash, client and server")
