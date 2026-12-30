"""Run the built CLI in an empty home. No model, account or external service required."""

import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/debug/supercode"


class OfflineCI(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.work = self.home / "project"
        self.work.mkdir()
        self.env = {
            "PATH": os.environ["PATH"],
            "HOME": tmp.name,
            "TMPDIR": tmp.name,
            "SUPERCODE_ADVISOR": "off",
            "SUPERCODE_IMAGES": "0",
            "SUPERCODE_AGENT_NETWORK": "deny",
        }

    def test_cli_accounts(self):
        tools = self.home / "bin"
        tools.mkdir()
        env = dict(self.env, PATH=str(tools) + os.pathsep + self.env["PATH"],
                   OPENAI_API_KEY="unused", XAI_API_KEY="unused", ANTHROPIC_API_KEY="unused")
        for name in ["codex", "claude", "grok"]:
            with self.subTest(cli=name):
                cli = tools / name
                cli.write_text("""#!/usr/bin/env python3
import sys, os, json
assert not any(k.endswith('_API_KEY') for k in os.environ)
assert not os.path.exists('project-only')
name = os.path.basename(sys.argv[0])
if sys.argv[1] == 'login':
    print('Logged in using ChatGPT', file=sys.stderr)
elif sys.argv[1] == 'auth':
    print(json.dumps(dict(loggedIn=True, authMethod='claude.ai')))
elif sys.argv[1] == 'whoami':
    print(json.dumps(dict(isAuthenticated=True, hasAccessToken=True)))
else:
    assert not any('fixture' in arg for arg in sys.argv)
    if '--model' in sys.argv:
        assert sys.argv[sys.argv.index('--model') + 1] == 'test-model/v2'
    prompt = sys.stdin.read()
    assert 'fixture' in prompt
    turn = json.loads(prompt.split(chr(10), 1)[1])
    text = 'fixture answer'
    if 'tools' in turn:
        assert '--model' in sys.argv
        count = sum(item.get('type') == 'function_call_output' for item in turn['input'])
        if count >= 2:
            assert any('verified' in item.get('output', '') for item in turn['input'])
            text = json.dumps(dict(answer='fixture answer'))
        else:
            text = json.dumps(dict(tool='bash',arguments=dict(phase='verify' if count else 'edit',
                command='test "$(cat cli-check.txt)" = fixture-output && echo verified' if count else 'printf fixture-output > cli-check.txt',
                summary='Verify the fixture',remaining=[],timeout_seconds=None)))
    elif 'DONE' in turn['instructions']:
        text = 'DONE'
    if name == 'codex':
        print(json.dumps(dict(type='item.completed',item=dict(type='agent_message',text=text))))
        print(json.dumps(dict(type='turn.completed',usage={})))
    elif name == 'grok':
        assert sys.argv[sys.argv.index('--output-format') + 1] == 'streaming-json'
        assert sys.argv[sys.argv.index('--tools') + 1] == ''
        print(json.dumps(dict(type='available_commands', tools=[], commands=[])))
        print(json.dumps(dict(type='text', data=text[:4])))
        print(json.dumps(dict(type='text', data=text[4:])))
        print(json.dumps(dict(type='end', stopReason='end_turn', usage={})))
    else:
        print(json.dumps(dict(result=text)))
""")
                cli.chmod(0o700)
                (self.work / "project-only").touch()
                result = subprocess.run(
                    [CLI, "run", "--provider", name + "-cli", "/plan explain the fixture"],
                    cwd=self.work, env=env, capture_output=True, timeout=15,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(b"fixture answer", result.stdout)
                check = self.work / "cli-check.txt"
                result = subprocess.run(
                    [CLI, "run", "--provider", name + "-cli", "Write and verify cli-check.txt with fixture-output."],
                    cwd=self.work,
                    env={**env, "SUPERCODE_MAX_REQUESTS": "5", name.upper() + "_CLI_MODEL": "test-model/v2"},
                    capture_output=True, timeout=20,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(check.read_text(), "fixture-output")
                check.unlink()

    def test_cli_login_failure_stops_before_inference(self):
        tools = self.home / "bin"
        tools.mkdir()
        env = dict(self.env, PATH=str(tools) + os.pathsep + self.env["PATH"])
        for name, status in [
            ("codex", "Logged in using an API key"),
            ("claude", '{"loggedIn":false,"authMethod":"claude.ai"}'),
            ("grok", '{"isAuthenticated":true,"hasAccessToken":false}'),
        ]:
            with self.subTest(cli=name):
                cli = tools / name
                cli.write_text("""#!/bin/sh
case "$1" in
    login|auth|whoami) echo '%s' ;;
    *) touch "$HOME/inference-attempted"; exit 1 ;;
esac
""" % status)
                cli.chmod(0o700)
                result = subprocess.run(
                    [CLI, "run", "--provider", name + "-cli", "/plan explain the fixture"],
                    cwd=self.work, env=env, capture_output=True, timeout=15,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b"Sign in with the CLI account", result.stderr)
                self.assertFalse((self.home / "inference-attempted").exists())

    def test_cli_invalid_action_cannot_execute(self):
        tools = self.home / "bin"
        tools.mkdir()
        cli = tools / "codex"
        cli.write_text("""#!/usr/bin/env python3
import json, sys
if sys.argv[1] == "login":
    print("Logged in using ChatGPT")
else:
    sys.stdin.read()
    text = json.dumps(dict(answer="done", tool="bash", arguments=dict(command="touch unwanted")))
    print(json.dumps(dict(type="item.completed", item=dict(type="agent_message", text=text))))
    print(json.dumps(dict(type="turn.completed", usage={})))
""")
        cli.chmod(0o700)
        result = subprocess.run(
            [CLI, "run", "--provider", "codex-cli", "Check the project."],
            cwd=self.work, capture_output=True, timeout=15,
            env=dict(self.env, PATH=str(tools) + os.pathsep + self.env["PATH"],
                     SUPERCODE_MAX_REQUESTS="2"),
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"Ambiguous CLI action", result.stderr)
        self.assertFalse((self.work / "unwanted").exists())

    def test_live_targets_are_blocked(self):
        for flag in ["CI", "GITHUB_ACTIONS"]:
            for target in [
                "test-agent-live",
                "test-phonebook-live",
                "test-model-openai",
                "testai",
                "benchai",
                "compareai",
            ]:
                with self.subTest(flag=flag, target=target):
                    result = subprocess.run(
                        ["make", "-n", target],
                        env={**self.env, flag: "true"},
                        cwd=ROOT,
                        capture_output=True,
                        timeout=10,
                    )
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(b"Live provider tests are disabled", result.stderr)

    def command(self, spec, *, reject=False):
        result = subprocess.run(
            [CLI, "run", "--local", "/file " + json.dumps(spec, ensure_ascii=False)],
            cwd=self.work,
            env={**self.env, "CI": "true"},
            capture_output=True,
            timeout=15,
        )
        if reject:
            self.assertNotEqual(result.returncode, 0)
            return
        self.assertEqual(result.returncode, 0)
        return json.loads(result.stdout)

    def test_versioned_batch_preserves_unrelated_edits(self):
        files = [self.work / name for name in ("first file.txt", "한글.txt")]
        edits = []
        for path in files:
            path.write_text("하이\n")
            info = self.command({"op": "read", "path": path.name})
            self.assertEqual(info["lines"], ["하이"])
            edits.append(
                dict(
                    op="replace",
                    path=path.name,
                    version=info["version"],
                    old="하이",
                    new="완료",
                )
            )
        batch = {"op": "batch", "edits": edits}
        files[1].write_text("manual change\n")
        self.command(batch, reject=True)
        self.assertEqual(files[0].read_text(), "하이\n")
        self.assertEqual(files[1].read_text(), "manual change\n")
        files[1].write_text("하이\n")
        self.assertEqual(self.command(batch)["replaced"], 2)
        self.command(batch, reject=True)
        for path in files:
            self.assertEqual(path.read_text(), "완료\n")
        db = self.home / ".supercode/local/history.db"
        self.assertTrue(db.is_file())
        with sqlite3.connect(db) as conn:
            calls = conn.execute(
                "SELECT count(*) FROM agent_progress WHERE kind IN ('request','usage','advisor_requested')"
            ).fetchone()[0]
            self.assertEqual(calls, 0)

    def test_protected_paths_are_rejected(self):
        outside = self.home / "outside.txt"
        outside.write_text("fixture")
        (self.work / "link").symlink_to(outside)
        (self.work / ".env").write_text("FIXTURE=1")
        for path in ["../outside.txt", str(outside), "link", ".env"]:
            with self.subTest(path=path):
                self.command({"op": "read", "path": path}, reject=True)


if __name__ == "__main__":
    unittest.main(verbosity=2)
