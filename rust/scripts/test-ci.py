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
