// Exercise the shipped app and actual Bash writes. Only the provider is scripted.
import { chromium, webkit } from 'playwright'
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import assert from 'node:assert/strict'

const root = mkdtempSync(join(tmpdir(), 'source-typing-'))
const work = join(root, 'app')
mkdirSync(work)
const command = `mkdir -p src && cat > ./src/main.go <<'GO'
package main

import "fmt"

func main() {
    fmt.Println("Hello from Supercode")
}
GO
python3 - <<'PY'
from pathlib import Path
Path("index.html").write_text("<main>Welcome to Supercode</main>")
PY
cat > Makefile <<'END'
run:
	echo ready
END`
const events = [
  { tool: 'bash', arguments: { phase: 'edit', command } },
  {
    tool: 'bash',
    arguments: {
      phase: 'verify',
      command: 'test -s src/main.go && test -s index.html && make run',
    },
  },
  {
    answer:
      'Created src/main.go and index.html with a Makefile. Verified with make run which printed ready.',
  },
  { answer: 'DONE' },
].map((item) =>
  JSON.stringify({
    type: 'item.completed',
    item: { type: 'agent_message', text: item.answer === 'DONE' ? 'DONE' : JSON.stringify(item) },
  }),
)
writeFileSync(
  join(root, 'codex'),
  `#!/bin/sh
if [ "$1" = login ]; then echo 'Logged in using ChatGPT'; exit 0; fi
cat >/dev/null
sleep 0.35
echo call >> "$HOME/count"
case $(wc -l < "$HOME/count" | tr -d ' ') in
${events.map((line, i) => i + 1 + ") printf '%s\\n' '" + line.replaceAll("'", "'\\''") + "' ;;").join('\n')}
*) exit 1 ;;
esac
echo '{"type":"turn.completed","usage":{"input_tokens":5,"output_tokens":8}}'
`,
  { mode: 0o700 },
)
const server = spawn(resolve('target/debug/supercode'), ['--provider', 'codex-cli', '--desktop'], {
  cwd: work,
  env: {
    HOME: root,
    PATH: root + ':/usr/bin:/bin:/usr/sbin:/sbin',
    LANG: 'en_US.UTF-8',
    SUPERCODE_MAX_REQUESTS: '4',
  },
  stdio: ['pipe', 'pipe', 'inherit'],
})
let browser
try {
  const { value: url } = await createInterface({ input: server.stdout })
    [Symbol.asyncIterator]()
    .next()
  assert.ok(url)
  browser = await (process.env.WEBKIT
    ? webkit.launch()
    : chromium.launch({ channel: 'chrome', args: ['--enable-unsafe-swiftshader'] }))
  const p = await browser.newPage({
    viewport: { width: 920, height: 900 },
    ...(process.env.VIDEO ? { recordVideo: { dir: process.env.VIDEO } } : {}),
  })
  p.setDefaultTimeout(9000)
  p.on('pageerror', (e) => console.log(e.message))
  await p.goto(url, { waitUntil: 'networkidle' })
  await p
    .locator('#input')
    .fill('Create a Go hello world, index.html and Makefile. Verify with make run.')
  await p.evaluate(() => {
    window.partial = []
    function observe() {
      const log = document.querySelector('#log').getBoundingClientRect()
      for (const caret of document.querySelectorAll('#log .patchCaret')) {
        const r = caret.getBoundingClientRect()
        const file = caret.closest('details').querySelector('summary').innerText.split('\n')[0]
        const len = caret.closest('details').querySelector('code').textContent.length
        if (r.top >= log.top && r.bottom <= log.bottom && len > 0) window.partial.push([file, len])
      }
      requestAnimationFrame(observe)
    }
    observe()
  })
  await p.click('#send')
  await p.waitForSelector('#send:disabled')
  await p.waitForSelector('#send:enabled', { timeout: 18000 })
  await p.waitForSelector('.typingPatch,.queuedEdit', { state: 'detached', timeout: 18000 })
  await p.waitForTimeout(350)
  const partial = await p.evaluate(() => window.partial)
  console.log(
    'visible:',
    [...new Set(partial.map((x) => x[0]))],
    (await p.locator('#log').innerText()).slice(-160),
  )
  for (const file of ['src/main.go', 'index.html', 'Makefile']) {
    const first = readFileSync(join(work, file), 'utf8').split('\n')[0]
    assert.ok(
      partial.some(([path, n]) => path.startsWith(file) && n < first.length),
      'No visible typing for ' + file,
    )
  }
  console.log('PASS actual workspace edits')
  await p.close()
  if (p.video()) console.log(await p.video().path())
} finally {
  await browser?.close()
  server.kill()
  rmSync(root, { recursive: true, force: true })
}
