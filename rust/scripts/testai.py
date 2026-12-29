"""Explicit local Mac acceptance matrix. No developer home or keys in the fixtures."""

import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile

if (
    "CI" in os.environ
    or "GITHUB_ACTIONS" in os.environ
    or platform.system() != "Darwin"
):
    raise SystemExit("testai requires a local Mac outside CI.")
parser = argparse.ArgumentParser()
options = parser.add_mutually_exclusive_group()
options.add_argument("--benchmark", action="store_true")
options.add_argument("--compare", action="store_true")
args = parser.parse_args()
benchmark = args.benchmark
key = "" if benchmark else os.environ.get("OPENAI_API_KEY", "").strip()
if not benchmark and not key:
    raise SystemExit("Export OPENAI_API_KEY for the two billable test cases.")
os.chdir(Path(__file__).resolve().parents[1])
if not Path("node_modules/ssh2").is_dir():
    raise SystemExit("Run npm ci in rust/ for the private SSH fixture.")

build_env = {
    k: os.environ[k]
    for k in ("PATH", "HOME", "RUSTFLAGS", "CARGO_HOME", "RUSTUP_HOME", "TMPDIR")
    if k in os.environ
}
subprocess.run(["make", "wasm"], check=True, env=build_env)
build = subprocess.run(
    ["cargo", "test", "--locked", "--no-run", "--message-format=json"],
    capture_output=True,
    env=build_env,
)
if build.returncode:
    raise SystemExit("Test compilation failed. Run make test-unit for diagnostics.")
artifacts = (json.loads(line) for line in build.stdout.splitlines())
(binary,) = [
    item["executable"]
    for item in artifacts
    if item.get("executable")
    and item["target"]["name"] == "supercode"
    and item["profile"]["test"]
]
providers = ("bench",) if benchmark else ("glimmer", "openai")
if args.compare:
    providers = ("local", "hybrid", "cloud")
for provider in providers:
    for mode in (("cli",) if args.compare else ("local", "ssh")):
        print(f"Testing {provider} / {mode}", flush=True)
        with tempfile.TemporaryDirectory(dir="/private/tmp") as home:
            env = dict(
                PATH=os.environ["PATH"],
                HOME=home,
                TMPDIR=home,
                SUPERCODE_TESTAI=provider + "-" + mode,
                SUPERCODE_ADVISOR="off",
                SUPERCODE_IMAGES="0",
                SUPERCODE_AGENT_NETWORK="deny",
                SUPERCODE_MAX_REQUESTS="24" if benchmark else "12",
                OLLAMA_MODEL="muse-glimmer-1.5:30b",
            )
            if provider == "openai":
                env.update(
                    OPENAI_API_KEY=key,
                    OPENAI_MODEL="gpt-5.4-mini",
                    SUPERCODE_MAX_REQUESTS="7",
                    SUPERCODE_MAX_TASK_USD="0.05",
                )
            if args.compare:
                env.update(
                    SUPERCODE_MAX_REQUESTS="8" if provider == "cloud" else "24",
                    SUPERCODE_MAX_TASK_USD="0.05",
                    OPENAI_MODEL="gpt-5.4-mini",
                )
                if provider == "cloud":
                    env["OPENAI_API_KEY"] = key
                if provider == "hybrid":
                    env["SUPERCODE_ADVISOR"] = "on"
                    # Automatic Advisor reads only saved credentials. This private
                    # throwaway home is outside the sandboxed project.
                    config = Path(home) / ".supercode"
                    config.mkdir(mode=0o700)
                    settings = config / "settings.jsonl"
                    settings.touch(mode=0o600)
                    settings.write_text(json.dumps(["OPENAI_API_KEY", key]) + "\n")
            test = "compare_cli" if args.compare else "repair"
            result = subprocess.run(
                [
                    binary,
                    "--ignored",
                    "--exact",
                    f"vibe::tests::testai::{test}",
                    "--nocapture",
                ],
                env=env,
                capture_output=True,
                timeout=900 if benchmark else 480,
            )
            lines = result.stdout.decode(errors="replace").splitlines()
            if result.returncode or not any(
                "test result: ok. 1 passed;" in s for s in lines
            ):
                # Never echo model/tool messages, environment or SSH paths.
                for s in lines:
                    if s.startswith("Stage: "):
                        print(s)
                raise SystemExit(f"Failed {provider} / {mode}")
            for s in lines:
                if s.startswith("PASS "):
                    print(s, flush=True)
