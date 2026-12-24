"""Opt-in, billable OpenAI smoke test. Supercode runs Bash with user permissions."""

import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

SOURCE = """def move(position, delta, width):
    return max(0, min(width, position - delta))
"""
TEST = """import unittest
from motion import move

class Movement(unittest.TestCase):
    def test_right(self):
        self.assertEqual(move(3, 2, 10), 5)
"""
PROMPT = """Fix movement in motion.py. A signed delta moves the player on a board
with cells 0 through width-1. Clamp at both edges. First run python3 -m unittest
to reproduce the failure in a separate Bash call. Preserve the existing test,
add regression tests for both edges in test_motion.py, then rerun the suite.
Only work in this directory. Use standard Python, no network or installs."""
CHECK = """from motion import move
for w in (1, 2, 7, 13):
    for x in range(w):
        for d in range(-15, 16):
            assert move(x, d, w) == min(w-1, max(0, x+d))
"""


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def run(root):
    require("CI" not in os.environ and "GITHUB_ACTIONS" not in os.environ, "Live tests disabled in CI.")
    key = os.getenv("OPENAI_API_CODE") or os.getenv("OPENAI_API_KEY")
    require(key, "Export OPENAI_API_KEY or OPENAI_API_CODE for this opt-in test.")
    binary = Path(__file__).resolve().parents[1] / "target/debug/supercode"
    home, work = root / "home", root / "project"
    home.mkdir()
    work.mkdir()
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(home),
        SUPERCODE_IMAGES="0",
        PYTHONDONTWRITEBYTECODE="1",
        TMPDIR=str(root),
        LANG="en_US.UTF-8",
    )
    (work / "motion.py").write_text(SOURCE)
    (work / "test_motion.py").write_text(TEST)
    (work / "notes.txt").write_text("unrelated edit")
    result = subprocess.run(
        [binary, "run", "--provider", "openai", PROMPT],
        cwd=work,
        env=dict(env, OPENAI_API_KEY=key),
        capture_output=True,
        timeout=240,
    )
    if result.returncode:
        import re

        statuses = re.findall(rb"\b[45]\d\d\b", result.stderr)
        raise SystemExit(
            f"Supercode failed ({result.returncode}), possible HTTP status {statuses[:1]}. Output withheld."
        )
    with sqlite3.connect(home / ".supercode/history.db") as db:
        rows = db.execute("SELECT kind,body FROM records ORDER BY id").fetchall()
    outputs = [body for kind, body in rows if kind == "output"]
    require(
        len(outputs) == sum(k == "command" for k, _ in rows), "Unpaired tool results"
    )
    require(any(k == "answer" and v.strip() for k, v in rows), "No saved answer")
    require(
        any(
            "FAILED (failures=" in out
            and not out.startswith("exit status: 0")
            and any(
                later.startswith("exit status: 0") and "\nOK" in later
                for later in outputs[i + 1 :]
            )
            for i, out in enumerate(outputs)
        ),
        "Missing failed reproduction or passing rerun",
    )
    require((work / "notes.txt").read_text() == "unrelated edit", "Unrelated edit lost")
    tests = (work / "test_motion.py").read_text()
    require("test_right" in tests and tests != TEST, "Missing regression tests")
    for args in (["-m", "unittest"], ["-c", CHECK]):
        check = subprocess.run(
            [sys.executable, *args], cwd=work, env=env, capture_output=True, timeout=10
        )
        require(check.returncode == 0, "Independent movement checks failed")
    # Prove the new tests catch each boundary bug independently.
    for expression in (
        "min(width-1, position+delta)",
        "max(0, min(width, position+delta))",
    ):
        (work / "motion.py").write_text(
            f"def move(position, delta, width): return {expression}\n"
        )
        mutant = subprocess.run(
            [sys.executable, "-m", "unittest"],
            cwd=work,
            env=env,
            capture_output=True,
            timeout=10,
        )
        require(
            mutant.returncode == 1 and b"FAIL:" in mutant.stderr,
            "Regression suite missed a boundary defect",
        )
    print(
        f"PASS OpenAI · {len(outputs)} Bash calls · reproduced and fixed · SQLite history · 713 movement cases · both boundary defects detected"
    )


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory).resolve())
