#!/bin/bash
set -euo pipefail
bin="$PWD/target/debug/supercode"
root=$(mktemp -d)
# WebKit needs its normal browser installation and OS storage services.
# Only the Playwright browser uses this path. The server keeps a disposable HOME.
if [[ ${BROWSER_CHANNEL:-} == webkit ]]; then
  export PLAYWRIGHT_HOME="$HOME"
  export PLAYWRIGHT_BROWSERS_PATH="$(node -p "require('path').dirname(require('path').dirname(require('playwright').webkit.executablePath()))")"
fi
export HOME="$root" SUPERCODE_VIBE_OLLAMA_PORT=18850 OLLAMA_MODEL=vibe-fixture
export SUPERCODE_ADVISOR=off
unset SUPERCODE_ORIGIN SUPERCODE_TLS OPENAI_API_KEY ANTHROPIC_API_KEY GEMINI_API_KEY XAI_API_KEY
export SUPERCODE_BIND=127.0.0.1:18845 SUPERCODE_URL=https://127.0.0.1:18845
mkdir "$root/project" "$root/.ssh"
touch "$root/project/demo.txt"
# Never invoke a developer's real CLI in automated tests.
mkdir "$root/bin"
cat >"$root/bin/fixture-cli" <<'FIXTURE'
#!/bin/sh
case "$(basename "$0") $1" in
  "codex login") echo "Logged in using ChatGPT" >&2 ;;
  "claude auth") echo '{"loggedIn":true,"authMethod":"claude.ai"}' ;;
  "grok whoami") echo '{"isAuthenticated":true,"hasAccessToken":true}' ;;
  "codex debug")
    test "$2" = models || exit 1
    echo '{"models":[{"slug":"codex-demo","visibility":"list"},{"slug":"internal","visibility":"hide"}]}' ;;
  "grok models")
    printf 'Available models:\n  - default\n  * grok-demo (default)\n  - grok-other\n' ;;
  "codex exec")
    exec python3 -c '
import json, sys
turn = json.loads(sys.stdin.read().split("\n", 1)[1])
assert "CLI transport fixture" in json.dumps(turn)
if "tools" not in turn:
    text = "DONE"
elif any("test passed" in item.get("output", "") for item in turn["input"]):
    text = json.dumps(dict(answer="Verified remote check."))
else:
    text = json.dumps(dict(tool="bash", arguments=dict(phase="verify", command="make test")))
print(json.dumps(dict(type="item.completed", item=dict(type="agent_message", text=text))))
print(json.dumps(dict(type="turn.completed", usage={})))
' ;;
  *) exit 1 ;;
esac
FIXTURE
chmod +x "$root/bin/fixture-cli"
for tool in claude grok codex; do ln -s fixture-cli "$root/bin/$tool"; done
export PATH="$root/bin:$PATH"
(
  cd "$root/project"
  exec "$bin" --headless
) > "$root/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rm -rf "$root"' EXIT
for i in {1..160}; do
  kill -0 "$pid"
  if grep -q 'TCP web' "$root/server.log"; then break; fi
  sleep .05
done
"$bin" client ls | grep -qx demo.txt
node scripts/browser.cjs
if grep -r -l -E "test-only-42|admin-only-42" "$root/.supercode" "$root/server.log"; then exit 1; fi
echo 'Browser, SSH and credential exclusion passed'
