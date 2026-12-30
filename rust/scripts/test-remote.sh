#!/bin/bash
set -euo pipefail
bin="$PWD/target/debug/supercode"
root=$(mktemp -d)
browser_cache="$HOME/Library/Caches/ms-playwright"
export HOME="$root"
export SUPERCODE_BIND=127.0.0.1:18943
unset SUPERCODE_ORIGIN SUPERCODE_TLS OPENAI_API_KEY
trap 'if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi; rm -rf "$root"' EXIT

# grep -q can close the pipe while the Rust CLI is still writing.
# Read the full response and keep matching lines out of the CI log.
matches() {
  grep "$@" > "$root/matches"
}

"$bin" init
echo KEEP=1 > "$root/.supercode/.env"
mkdir "$root/demo"
if [[ ${SUPERCODE_TEST_MP4:-} == 1 ]]; then
  mkdir -p "$root/demo/node_modules" "$root/Library/Caches/ms-playwright"
  cp -R node_modules/playwright node_modules/playwright-core "$root/demo/node_modules/"
  cp -cR "$browser_cache"/webkit-* "$browser_cache"/chromium_headless_shell-* "$browser_cache"/ffmpeg-* "$root/Library/Caches/ms-playwright/"
fi
echo sample > "$root/demo/sample.txt"
(
  cd "$root/demo"
  exec "$bin" server --local
) > "$root/server.log" 2>&1 &
pid=$!
for i in {1..100}; do
  kill -0 "$pid"
  if grep -q 'TCP web' "$root/server.log"; then break; fi
  sleep .05
done
"$bin" client --url "https://$SUPERCODE_BIND" ls | matches -x sample.txt
node web/smoke.mjs
"$bin" client --url "https://$SUPERCODE_BIND" '/context' | matches 'History since last summary'
"$bin" client --url "https://$SUPERCODE_BIND" '/cost' | matches 'Session usage'
"$bin" client --url "https://$SUPERCODE_BIND" '/tasks' | matches 'Recent goals'
"$bin" client --url "https://$SUPERCODE_BIND" '/outputs' | matches 'Saved results'
grep -qx KEEP=1 "$root/.supercode/.env"
(
  cd "$root/demo"
  "$bin" memory --local Test | matches -x 'Example note'
)
"$bin" client --url "https://$SUPERCODE_BIND" '/search landing' | matches welcome.png
"$bin" client --url "https://$SUPERCODE_BIND" '!"$SUPERCODE" search --local --kind image mockup' | matches welcome.png
(
  cd "$root/demo"
  "$bin" store --local sample.txt
  "$bin" search --local --kind text sample | matches sample.txt
)
"$bin" client --url "https://$SUPERCODE_BIND" '/rename Restored session' | matches 'Restored session'
"$bin" client --url "https://$SUPERCODE_BIND" '/cd sub dir' | matches '/demo/sub dir$'
kill "$pid"
wait "$pid"
pid=''
(
  cd "$root/demo"
  exec "$bin" server --local
) > "$root/restart.log" 2>&1 &
pid=$!
for i in {1..100}; do
  kill -0 "$pid"
  if grep -q 'TCP web' "$root/restart.log"; then break; fi
  sleep .05
done
"$bin" client --url "https://$SUPERCODE_BIND" /sessions | matches 'Parallel work'
"$bin" client --url "https://$SUPERCODE_BIND" /sessions | matches 'Restored session'
"$bin" client --url "https://$SUPERCODE_BIND" pwd | matches -Fx "$(cd "$root/demo/sub dir" && pwd -P)"
echo "HTTP/3, SQLite, wallet restart, web and Bash search passed"
