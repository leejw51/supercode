#!/bin/bash
set -euo pipefail
bin="$PWD/target/debug/supercode"
root=$(mktemp -d)
export HOME="$root" SUPERCODE_VIBE_OLLAMA_PORT=18850 OLLAMA_MODEL=vibe-fixture
export SUPERCODE_ADVISOR=off
unset SUPERCODE_ORIGIN SUPERCODE_TLS OPENAI_API_KEY ANTHROPIC_API_KEY GEMINI_API_KEY XAI_API_KEY
export SUPERCODE_BIND=127.0.0.1:18845 SUPERCODE_URL=https://127.0.0.1:18845
mkdir "$root/project" "$root/.ssh"
touch "$root/project/demo.txt"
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
