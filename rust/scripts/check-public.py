"""Offline review of staged paths and unpublished commits. Never print matched values."""

from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, stderr=subprocess.DEVNULL)


SENSITIVE = re.compile(
    rb"(?i)(?:^|/)(?:\.env(?:\..*)?|id_rsa|id_ed25519|\.ssh|\.aws|\.supercode|\.gnupg)(?:/|$)|"
    rb"\.(?:key|pem|p12|pfx|p8|keystore|db(?:-wal|-shm)?|sqlite3?|jsonl|log|mobileprovision)$"
)
PATTERNS = {
    "private tailnet": rb"(?i)\b(?!example\.ts\.net\b)[a-z0-9-]+\.ts\.net\b",
    "private key": rb"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----",
    "API token": rb"(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza)[a-zA-Z0-9_-]{24,}",
    "wallet or raw key": rb"(?i)\b0x(?:[a-f0-9]{40}|[a-f0-9]{64})\b",
    "raw key": rb"(?i)(?:^|[\x22\x27= :])[a-f0-9]{64}(?:$|[\x22\x27, ])",
    "secret value": rb"(?i)\b(?:api[_-]?key|private[_-]?key|mnemonic|seed[_ -]?phrase|access[_-]?token|password)\b[\"']?\s*[:=]\s*[\"']?[a-z0-9+/_=-]{20,}",
    "recovery phrase": rb"(?:^|[\"'=:\x60])\s*(?:[a-z]{3,9} ){11,23}[a-z]{3,9}\s*(?:$|[\"'\x60])",
    "personal path": rb"(?:/(?:Users|Volumes|home)/|[A-Za-z]:\\Users\\)[^/\s\"']+[/\\]",
    "email": rb"[\w.+-]+@(?!users\.noreply\.github\.com\b|[\w.-]+\.invalid\b)[\w-]+(?:\.[\w-]+)+",
    "embedded credentials": rb"https?://[^/\s]+:[^/\s]+@",
}
PATTERNS = {name: re.compile(pattern) for name, pattern in PATTERNS.items()}


def check(change, label):
    issues = set()
    path = b""
    for line in change.splitlines():
        if line.startswith(b"+++ b/"):
            path = line[6:]
            if SENSITIVE.search(path) or PATTERNS["email"].search(path):
                issues.add("private file")
        elif line.startswith(b"+"):
            if path.endswith(b"Cargo.lock") and line.startswith(b'+checksum = '):
                continue
            for kind, pattern in PATTERNS.items():
                if pattern.search(line[1:]):
                    issues.add(kind)
        elif line.startswith(b"Binary files "):
            issues.add("binary requires separate review")
    if issues:
        print(label, "review required:", ", ".join(sorted(issues)))
    return not issues


def main():
    flags = ["--no-ext-diff", "--no-textconv", "--no-renames", "--unified=0"]
    ok = check(git("diff", "--cached", *flags), "index")
    ok = check(git("diff", *flags), "working tree") and ok
    base = sys.argv[1] if len(sys.argv) == 2 else "@{upstream}"
    upstream = (
        git("rev-parse", "--verify", "--end-of-options", base + "^{commit}")
        .strip()
        .decode()
    )
    commits = git("rev-list", upstream + "..HEAD").splitlines()
    for commit in commits:
        sha = commit.decode()
        meta = git("show", "-s", "--format=%ae%n%ce%n%B", sha)
        if not all(
            addr.endswith((b"@users.noreply.github.com", b".invalid"))
            for addr in meta.splitlines()[:2]
        ):
            print(sha[:8], "review author and committer metadata")
            ok = False
        msg = b"\n".join(b"+" + line for line in meta.splitlines()[2:])
        ok = (
            check(
                msg
                + b"\n"
                + git("show", "--format=", "--diff-merges=first-parent", *flags, sha),
                sha[:8],
            )
            and ok
        )
    if not ok:
        raise SystemExit(1)
    print(
        "No configured patterns detected in tracked changes and",
        len(commits),
        "local commits.",
    )


if __name__ == "__main__":
    main()
