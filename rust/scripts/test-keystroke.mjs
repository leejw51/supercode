import { chromium } from 'playwright'
import { build } from 'esbuild'
import assert from 'node:assert/strict'
const browser = await chromium.launch({ channel: 'chrome', args: ['--enable-unsafe-swiftshader'] })
try {
  const p = await browser.newPage({ viewport: { width: 920, height: 850 } })
  const errors = []
  p.on('pageerror', (e) => errors.push(e.message))
  const { outputFiles } = await build({
    stdin: {
      contents: "import * as api from './web/live-code.js'; Object.assign(window,api)",
      resolveDir: process.cwd(),
    },
    bundle: true,
    write: false,
  })
  await p.route('http://preview.test/**', (route) => {
    const path = new URL(route.request().url()).pathname
    if (['/activity-file.png', '/activity-folder.png'].includes(path))
      return route.fulfill({ path: 'web' + path })
    return route.fulfill({
      contentType: 'text/html',
      body: '<select id="language"></select><div id="log" style="display:block;max-width:840px;margin:auto"></div>',
    })
  })
  await p.goto('http://preview.test/')
  await p.addStyleTag({ path: 'web/style.css' })
  await p.addScriptTag({ path: 'web/sparks.bundle.js' })
  await p.addScriptTag({ content: outputFiles[0].text })
  await p.evaluate(() => {
    window.typed = []
    const original = window.keyStroke
    window.keyStroke = (body, caret, chunk, target) => {
      if (chunk) window.typed.push(chunk)
      return original(body, caret, chunk, target)
    }
    taskKeys(document.getElementById('log'), true)
  })
  await p.waitForSelector('.taskKeys .keyStage', { timeout: 3000 })
  await p.waitForTimeout(1300)
  assert.ok(await p.locator('.taskKeys .keyStage').isVisible())
  const layout = () =>
    p.locator('.taskKeys .keyStage, .taskKeys .coffeeArt').evaluateAll((els) =>
      els.map((el) => {
        const { left, width, height } = el.getBoundingClientRect()
        return [left, width, height, getComputedStyle(el).opacity]
      }),
    )
  const fixed = await layout()
  assert.equal(fixed.length, 2)
  assert.ok(fixed.every(([, w, h, opacity]) => w > 0 && h > 0 && opacity === '1'))
  for (const kind of ['search', 'read', 'edit', 'debug', 'test', 'run']) {
    await p.evaluate(
      (kind) => taskKeys(document.getElementById('log'), true, { kind, files: ['main.rs'] }),
      kind,
    )
    assert.equal(await p.locator('.taskKeys .keyStage').count(), 1)
    assert.deepEqual(await layout(), fixed)
    assert.match(await p.locator('.keyStatus').textContent(), /main.rs/)
  }
  assert.deepEqual(await p.evaluate(() => window.typed), [])
  for (const [id, kind] of [
    [1, 'search'],
    [2, 'read'],
  ]) {
    await p.evaluate(
      ({ id, kind }) =>
        taskKeys(document.getElementById('log'), true, { kind, id, files: ['main.rs'] }),
      { id, kind },
    )
    await p.waitForFunction(
      (kind) => document.querySelector('.keyStatus').textContent.includes(kind + ' ↵'),
      kind,
      { timeout: 2000 },
    )
  }
  assert.equal(await p.evaluate(() => window.typed.join('')), 'search\nread\n')
  await p.waitForTimeout(340)
  await p.evaluate(() => {
    window.typed = []
  })
  const patchLines = Array.from({ length: 20 }, (_, i) => '    let value_' + i + ' = ' + i + ';')
  await p.evaluate((lines) => {
    const log = document.getElementById('log')
    window.timeline = {
      steps: [{ id: 1, kind: 'edit', files: ['example.rs'] }],
      patches: ['diff --git a/example.rs b/example.rs\n@@ -0,0 +1,20 @@\n+' + lines.join('\n+')],
    }
    showSteps(log, window.timeline)
  }, patchLines)
  const count = () => p.locator('.insert:not(.pendingCode)').count()
  await p.waitForFunction(() => document.querySelectorAll('.insert:not(.pendingCode)').length >= 2)
  const a = await count()
  assert.ok(a < 20)
  await p.evaluate(() => {
    const log = document.getElementById('log')
    const retained = log.querySelector('.edits')
    log.replaceChildren()
    showSteps(log, window.timeline, true, retained)
  })
  const beforeTyping = await p.evaluate(() => window.typed.join('').length)
  await p.waitForTimeout(1000)
  const characters = (await p.evaluate(() => window.typed.join('').length)) - beforeTyping
  console.log('Measured characters per second:', characters)
  assert.ok(characters >= 10 && characters <= 42)
  assert.ok((await count()) < 20)
  await p.waitForSelector('.typingPatch', { state: 'detached', timeout: 26000 })
  assert.deepEqual(await p.locator('.insert code').allTextContents(), patchLines)
  assert.equal(await p.evaluate(() => window.typed.join('')), patchLines.join('\n'))
  await p.evaluate(() => {
    window.typed = []
    document.getElementById('log').replaceChildren()
  })
  await p.waitForTimeout(600)
  assert.deepEqual(await p.evaluate(() => window.typed), [])
  await p.evaluate(() => {
    const log = document.getElementById('log')
    const test = (step) => showSteps(log, { steps: [{ files: [], kind: 'run', ...step }] })
    test({ id: 3, state: 'done' })
    if (document.querySelector('.taskKeys').dataset.scene === 'power')
      throw Error('ordinary run triggered power')
    test({ id: 4, state: 'done', build: true })
  })
  await p.waitForSelector('[data-scene="power"]', { timeout: 1200 })
  assert.deepEqual(await layout(), fixed)
  const boost = await p.locator('.taskKeys').getAttribute('data-boost')
  await p.evaluate(() =>
    showSteps(document.getElementById('log'), {
      steps: [{ files: [], kind: 'run', id: 4, state: 'done', build: true }],
    }),
  )
  assert.equal(await p.locator('.taskKeys').getAttribute('data-boost'), boost)
  await p.evaluate(() =>
    showSteps(document.getElementById('log'), {
      steps: [{ files: [], kind: 'run', id: 5, state: 'failed', build: true }],
    }),
  )
  await p.waitForSelector('[data-scene="error"]', { timeout: 1200 })
  assert.deepEqual(await layout(), fixed)
  await p.evaluate(() => taskKeys(document.getElementById('log'), false))
  await p.waitForSelector('.taskKeys', { state: 'detached', timeout: 1800 })
  const code = 'fn main() { println!("Hello ✨"); }\n'.repeat(45)
  await p.evaluate(
    (code) => showCode(document.querySelector('#log'), { file: 'main.rs', line: 1, code }),
    code,
  )
  await p.waitForSelector('.keyStage', { timeout: 3000 })
  await p.waitForFunction(() => document.querySelector('.keyStage')?.toDataURL().length > 24000)
  if (process.env.KEY_CAPTURE) await p.screenshot({ path: process.env.KEY_CAPTURE })
  await p.waitForSelector('.keyStage', { state: 'detached', timeout: 73000 })
  assert.equal(
    await p
      .locator('.liveLine code')
      .allTextContents()
      .then((x) => x.join('\n')),
    code,
  )
  await p.evaluate((code) => {
    stopCode()
    showSteps(document.querySelector('#log'), {
      steps: [
        {
          id: 1,
          kind: 'edit',
          files: ['main.rs'],
          changes: [
            { action: 'create', path: 'main.rs' },
            { action: 'delete', path: 'old.rs' },
          ],
        },
      ],
      patches: [
        'diff --git a/main.rs b/main.rs\n@@ -1 +1 @@\n+' + code.trim().replaceAll('\n', '\n+'),
      ],
    })
  }, code)
  await p.waitForSelector('.fileShard', { state: 'attached', timeout: 1200 })
  await p.waitForSelector('.keyDeck', { timeout: 1200 })
  await p.locator('.diffBody').dispatchEvent('pointerdown')
  assert.equal(
    await p
      .locator('.insert code')
      .allTextContents()
      .then((x) => x.join('\n')),
    code.trim(),
  )
  // A single command can write several files and finish before the next poll.
  const files = [
    ['src/main.rs', 'fn main() { println!("Hello"); }'],
    ['web/index.html', '<main>Quiz</main>'],
    ['Makefile', 'run:\n\tcargo run'],
  ]
  await p.evaluate((files) => {
    const log = document.querySelector('#log')
    log.replaceChildren()
    taskKeys(log, true)
    window.typed = []
    const diffs = files.map(
      ([file, text]) =>
        'diff --git a/' +
        file +
        ' b/' +
        file +
        '\n@@ -0,0 +1,1 @@\n+' +
        text.replaceAll('\n', '\n+') +
        '\n',
    )
    const timeline = { steps: [{ id: 1, kind: 'edit', files: [] }], patches: [diffs[0] + diffs[1]] }
    showSteps(log, timeline)
    const edits = log.querySelector('.edits')
    const caret = log.querySelector('.patchCaret')
    timeline.patches.push(diffs[2])
    showSteps(log, timeline)
    log.replaceChildren()
    showSteps(log, timeline, true, edits)
    if (!caret || caret !== log.querySelector('.patchCaret')) throw Error('lost first file')
    taskKeys(log, false, null, false, true)
  }, files)
  for (const [path, text] of files) {
    await p.waitForFunction(
      ([path, text]) => {
        const current = document.querySelector('.typingPatch')
        const length = current?.querySelector('.diffBody')?.querySelector('code')
          ?.textContent.length
        return (
          current?.querySelector('strong')?.textContent === path &&
          length > 0 &&
          length < text.length
        )
      },
      [path, text],
      { timeout: 3500 },
    )
    assert.ok(await p.locator('.taskKeys .keyStage').isVisible())
  }
  await p.waitForSelector('.taskKeys', { state: 'detached', timeout: 4000 })
  assert.equal(
    await p.evaluate(() => window.typed.join('')),
    files.map(([, code]) => code).join(''),
  )
  assert.equal(await p.locator('.fileEdit[open]').count(), files.length)
  console.log(
    'PASS multi-file source typing, incremental progress, final refresh and keyboard lifetime',
  )
  await p.emulateMedia({ reducedMotion: 'reduce' })
  await p.evaluate(
    (code) => showCode(document.querySelector('#log'), { file: 'main.rs', line: 1, code }),
    code,
  )
  await p.waitForSelector('.liveCaret')
  assert.equal(await p.locator('.keyStage').count(), 0)
  assert.deepEqual(errors, [])
  console.log('PASS live draft, hand canvas, file changes, patch skip, reduced motion')
} finally {
  await browser.close()
}
