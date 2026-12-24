"""Real local model, synthetic workspace, independent acceptance checks."""

import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
from urllib.request import build_opener, ProxyHandler

binary = Path(__file__).resolve().parents[1] / "target/debug/supercode"
model = os.environ.get("OLLAMA_MODEL", "qwen3:1.7b")
with build_opener(ProxyHandler({})).open(
    "http://127.0.0.1:11434/api/tags", timeout=5
) as res:
    available = json.load(res)["models"]
if not any(
    m["name"] == model
    and m.get("size", 0) > 1000000
    and not m.get("remote_host")
    and "cloud" not in model.lower()
    for m in available
):
    raise SystemExit("Install a local, tool-capable Ollama model first.")
with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp) / "home"
    work = Path(tmp) / "project"
    home.mkdir()
    work.mkdir()
    original = "def add(a, b):\n    return a - b\n"
    test = "from calc import add\nassert add(3, 2) == 5\nprint('PASS')\n"
    (work / "calc.py").write_text(original)
    (work / "check.py").write_text(test)
    env = dict(
        PATH=os.environ["PATH"],
        HOME=str(home),
        TMPDIR=tmp,
        SUPERCODE_IMAGES="0",
        OLLAMA_MODEL=model,
        SUPERCODE_MAX_REQUESTS="12",
    )
    prompt = """Fix calc.py in this directory. It currently contains:
def add(a, b):
    return a - b
Change subtraction to addition. Use the bash tool to edit calc.py, then a separate bash call with phase verify to run python3 check.py. Do not change check.py. No network or installs. Stop after verification."""
    result = subprocess.run(
        [binary, "run", "--local", prompt],
        cwd=work,
        env=env,
        timeout=240,
        capture_output=True,
    )
    with sqlite3.connect(home / ".supercode/local/history.db") as db:
        events = db.execute(
            "SELECT kind,detail FROM agent_progress ORDER BY id"
        ).fetchall()
    print(model, "exit", result.returncode, "events", [k for k, _ in events])
    if result.returncode:
        print(result.stderr.decode(errors="replace")[-420:])
    assert (work / "check.py").read_text() == test
    assert (work / "calc.py").read_text() != original, "No edit"
    subprocess.run(
        [
            "python3",
            "-c",
            "from calc import add; assert all(add(a,b)==a+b for a in range(-5,6) for b in range(-5,6))",
        ],
        cwd=work,
        env=env,
        check=True,
        timeout=5,
    )
    assert any(
        k == "result"
        and json.loads(v)["status"] == 0
        and "PASS" in json.loads(v)["tail"]
        for k, v in events
    )
    assert result.returncode == 0 and events[-1][0] == "done"
    print("PASS local edit, verification, SQLite and 121 independent checks")
