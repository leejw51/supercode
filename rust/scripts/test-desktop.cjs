// Use a disposable home so neither the local owner nor any provider keys are used.
const { webkit } = require('playwright')
const { spawn } = require('node:child_process')
const { createInterface } = require('node:readline')
const { once } = require('node:events')
const { mkdirSync, mkdtempSync, realpathSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { resolve, join } = require('node:path')
const assert = require('node:assert/strict')

async function test() {
  const home = mkdtempSync(join(tmpdir(), 'supercode-test-'))
  let backend, exited, browser
  async function start() {
    backend = spawn(resolve(process.argv[2] || 'target/debug/supercode'), ['--desktop'], {
      cwd: home,
      env: { HOME: home, PATH: process.env.PATH },
      stdio: ['pipe', 'pipe', 'ignore'],
    })
    exited = once(backend, 'exit')
    const lines = createInterface({ input: backend.stdout })[Symbol.asyncIterator]()
    return new URL((await lines.next()).value)
  }
  async function stop() {
    if (!backend) return
    backend.stdin.end()
    const timer = setTimeout(() => backend.kill('SIGKILL'), 5000)
    try {
      const [status] = await exited
      assert.equal(status, 0)
    } finally {
      clearTimeout(timer)
      backend = null
    }
  }
  try {
    const url = await start()

    assert.equal(url.hostname, '127.0.0.1')
    assert.match(url.pathname, /^\/[a-f0-9]{64}\/index\.html$/)
    assert.equal((await fetch(url.origin + '/api', { method: 'POST' })).status, 404)
    assert.equal(
      (
        await fetch(new URL('api', url), {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: '{"action":"challenge"}',
        })
      ).status,
      403,
    )
    browser = await webkit.launch()
    const page = await browser.newPage()
    page.setDefaultTimeout(20000)
    await page.goto(url.href)
    await page.waitForSelector('#desk')
    await page.reload()
    await page.waitForSelector('#desk')
    assert.equal(await page.isVisible('#login'), false)
    assert.equal(await page.isVisible('#logout'), false)
    await page.waitForSelector('#sessions .chosen')
    const historyBeforeClear = await page.textContent('#log')
    await page.fill('#input', '작성 중인 프롬프트\nsecond line')
    await page.click('#clearPrompt')
    assert.equal(await page.inputValue('#input'), '')
    assert.equal(await page.evaluate(() => document.activeElement.id), 'input')
    assert.equal(await page.textContent('#log'), historyBeforeClear)
    assert.equal(await page.isVisible('#taskProgress'), false)
    await page.waitForSelector('#tokenMeter')
    assert.equal(await page.textContent('#meterCloudCount'), '0')
    assert.equal(await page.isVisible('#meterPrice'), false)
    const tally = {
      local: { tokens: 2100, input: 2000, output: 100, calls: 2 },
      cloud: { tokens: 920, input: 900, output: 20, calls: 1, usd: 0.002, cost: 'USD 0.002000' },
    }
    const code = [
      'pub fn quicksort(values: &mut [i32]) {',
      '    if values.len() < 2 { return; }',
      '    let last = values.len() - 1;',
      '    let pivot = values[last];',
      '    let mut split = 0;',
      '    for i in 0..last {',
      '        if values[i] < pivot {',
      '            values.swap(i, split);',
      '            split += 1;',
      '        }',
      '    }',
      '    values.swap(last, split);',
      '    let (left, right) = values.split_at_mut(split);',
      '    quicksort(left);',
      '    quicksort(&mut right[1..]);',
      '}',
    ]
    const patch = [
      'diff --git a/src/sort.rs b/src/sort.rs',
      '@@ -1,3 +1,16 @@',
      ' ' + code[0],
      '-    todo!()',
      ...code.slice(1, -1).map((s) => '+' + s),
      ' }',
      '',
    ].join('\n')
    const timeline = { steps: [], patches: [] }
    let run, draft, coding
    await page.route('**/api', (route) => {
      const req = route.request().postDataJSON()
      if (req.action === 'session-usage') return route.fulfill({ json: tally })
      if (req.action === 'run') {
        run = route
        return
      }
      if (req.action === 'progress')
        return route.fulfill({
          json: {
            busy: true,
            label: 'Preparing Bash',
            recent: ['API #5 · Cost unavailable'],
            timeline,
            source: draft,
            coding,
          },
        })
      return route.continue()
    })
    await page.fill('#input', 'Implement quicksort in Rust and run the tests.')
    await page.click('#send')
    for (const [kind, files] of [
      ['search', []],
      ['read', ['src/lib.rs', 'src/sort.rs']],
      ['edit', ['src/sort.rs']],
    ]) {
      if (timeline.steps.length) timeline.steps.at(-1).state = 'done'
      timeline.steps.push({ kind, files, id: timeline.steps.length + 1 })
      await page.waitForSelector('.workStep[data-kind="' + kind + '"]')
    }
    await page.waitForSelector('.taskKeys[data-scene="coffee"]')
    coding = { seq: 1, phase: 'writing', chars: 2, text: 'Hi' }
    await page.waitForSelector('#liveReply:text("Hi")')
    const keys = page.locator('.taskKeys')
    assert.equal(await keys.getAttribute('data-scene'), 'work')
    assert.ok(await keys.evaluate((el) => Number(el.dataset.typingUntil) > performance.now()))
    await page.waitForSelector('.taskKeys[data-scene="coffee"]', { timeout: 4500 })
    assert.equal(await keys.getAttribute('data-boost'), null)
    console.log('PASS immediate short reply, typing burst and idle coffee')
    assert.doesNotMatch(await page.textContent('#log'), /API #5|Cost unavailable/)
    draft = { file: 'src/sort.rs', line: 1, code: code.slice(0, 2).join('\n') + '\n' }
    await page.waitForSelector('.liveBody code:has-text("return")')
    await page.click('.followCode')
    draft = { ...draft, code: code.join('\n') + '\n' }
    await page.waitForTimeout(420)
    assert.doesNotMatch(await page.textContent('.liveBody'), /right/)
    await page.click('.followCode')
    await page.waitForSelector('.liveBody code:text("right[1..]")')
    assert.equal(await page.locator('.liveCode').count(), 1)
    assert.equal(await page.locator('.liveViewport > canvas.liveTrail').count(), 1)
    assert.equal(await page.locator('.liveCaret canvas').count(), 0)
    await page.waitForSelector('.liveTrail', { state: 'hidden', timeout: 3000 })
    assert.equal(await page.locator('.liveCaret').count(), 1)
    await page.waitForSelector('#meterCloudCount:text("920")')
    assert.match(await page.textContent('#meterPrice'), /0\.002/)
    await page.click('#tokenMeter')
    assert.match(await page.textContent('#meterRows'), /In 900.*Out 20/)
    await page.click('#meterClose')
    tally.cloud = { tokens: 1500, input: 1350, output: 150, calls: 2, usd: null, partialCost: true }
    await page.waitForSelector('#meterPrice', { state: 'hidden' })
    await page.waitForFunction(
      () => document.querySelector('#meterCloudCount').textContent.replace(/\D/g, '') === '1500',
    )
    assert.equal(await page.isVisible('#tokenMeter'), true)
    console.log('PASS animated usage and token-only fallback')
    draft = null
    timeline.steps.at(-1).state = 'done'
    timeline.steps.push({ kind: 'test', id: 4, files: [] })
    timeline.steps[2].changes = [
      { path: 'old.rs', kind: 'file', action: 'delete' },
      { path: 'old', kind: 'folder', action: 'delete' },
    ]
    timeline.patches.push(patch)
    await page.waitForSelector('.fileEdit .insert')
    assert.deepEqual(await page.locator('.fileEdit .insert code').allTextContents(), code.slice(1,-1))
    assert.equal(await page.locator('.typingPatch,.queuedEdit,.pendingCode').count(), 0)
    console.log('PASS immediate full patch')
    assert.equal(await page.locator('.fileEvent[data-action=delete]').count(), 2)
    assert.equal(await page.locator('.fileEdit .delete').count(), 1)
    assert.equal(await page.locator('.liveCode').count(), 0)
    await page.click('.fileEdit summary')
    await page.click('[data-kind="edit"] .workFiles code')
    await page.waitForSelector('.fileEdit[open] .insert')
    timeline.steps.at(-1).state = 'done'
    await run.fulfill({ json: { ok: true, timeline, usage: 'API #5 · Cost unavailable' } })
    await page.waitForSelector('.workSummary')
    assert.doesNotMatch(await page.textContent('#log'), /API #5|Cost unavailable/)
    await page.unroute('**/api')
    await page.reload()
    await page.waitForSelector('#sessions .chosen')
    // A long generation gets one short receipt followed by read-only status requests.
    const quiz = 'write coding rust coding quiz\nbackend, frontend in rust'
    let receipt,
      reads = 0,
      submissions = 0
    await page.route('**/api', (route) => {
      const body = route.request().postDataJSON()
      if (body.action === 'run') {
        submissions++
        receipt = body
        return route.fulfill({ json: { pending: true } })
      }
      if (body.action === 'progress-stream') {
        assert(receipt)
        const item = { coding: { phase: 'writing', seq: 2, chars: 2, text: '안녕' } }
        return route.fulfill({ contentType: 'application/x-ndjson', body: JSON.stringify(item) + '\n' })
      }
      if (body.action === 'progress')
        return route.fulfill({ json: { busy: true, label: '🧭 Planning the next step', coding: {phase:'connected', seq:1, chars:0} } })
      if (body.action === 'run-result') {
        assert.equal(body.requestId, receipt.requestId)
        assert.equal(body.session, receipt.session)
        reads++
        return route.fulfill({
          json:
            reads === 1
              ? { pending: true }
              : { ok: true, local: true, output: 'quiz test complete' },
        })
      }
      return route.continue()
    })
    await page.fill('#input', quiz)
    await page.click('#send')
    await page.waitForSelector('#liveReply:has-text("안녕")')
    await page.waitForSelector('#taskStatus:has-text("Responding · 2 chars")')
    await page.waitForSelector('#log .agent:has-text("quiz test complete")')
    assert.equal(await page.isVisible('#liveReply'), false)
    assert.equal(submissions, 1)
    assert.equal(receipt.input, quiz)
    assert.equal(receipt.background, true)
    assert.equal(reads, 2)
    await page.unroute('**/api')
    console.log('PASS quiz prompt receipt and completion')
    await page.fill('#input', '!mkdir preview && touch preview/demo.rs')
    await page.click('#send')
    await page.waitForSelector('.fileEvent[data-action="create"]')
    await page.waitForFunction(() =>
      [...document.querySelectorAll('.objectIcon img')].every((img) => img.naturalWidth > 0),
    )
    assert.equal(await page.locator('.fileEvent').count(), 2)
    assert.match(await page.textContent('.fileEvents'), /preview\/demo.rs/)
    await page.waitForSelector('#send:enabled')
    // Drop the long POST response after dispatch. The backend must run exactly once.
    let attempts = 0
    let accepted
    await page.route('**/api', async (route) => {
      const body = route.request().postDataJSON()
      if (body.action !== 'run') return route.continue()
      attempts++
      accepted = route.fetch()
      await page.waitForTimeout(200)
      await route.abort('failed')
    })
    await page.fill('#input', '!sleep 2 && echo recovered-once')
    await page.click('#send')
    await page.waitForSelector('#alert:has-text("Reconnected")', { timeout: 5000 })
    assert(await page.isDisabled('#send'))
    await accepted
    await page.waitForSelector('#log .shell:has-text("recovered-once")', { timeout: 6000 })
    await page.waitForSelector('#send:enabled')
    assert.equal(attempts, 1)
    assert.equal(await page.inputValue('#input'), '')
    assert.doesNotMatch(await page.textContent('#log'), /Load failed|Failed to fetch/)
    await page.unroute('**/api')
    console.log('PASS lost task response recovered without resubmission')
    await page.fill('#input', '!sleep 1')
    await page.click('#send')
    await page.waitForSelector('#taskProgress')
    await page.waitForSelector('#taskProgress', { state: 'hidden' })
    for (const key of ['Control+c', 'Control+z', 'button']) {
      await page.fill('#input', '!sleep 30')
      await page.click('#send')
      await page.waitForFunction(() =>
        document.querySelector('#taskStatus').textContent.startsWith('Running Bash'),
      )
      if (key === 'button') await page.click('#cancelTask')
      else await page.keyboard.press(key)
      await page.waitForSelector('#taskProgress', { state: 'hidden', timeout: 4000 })
      assert.match(await page.textContent('#log'), /Cancelled/)
    }
    await page.fill('#input', '!echo back-in-service')
    await page.click('#send')
    await page.waitForFunction(() =>
      [...document.querySelectorAll('#log .shell')].some((el) =>
        el.textContent.includes('back-in-service'),
      ),
    )
    await page.click('#clearSession')
    await page.click('#vibeCancelClear')
    assert.equal(await page.locator('.historyDust').count(), 0)
    assert.match(await page.textContent('#log'), /back-in-service/)
    const title = await page.innerText('#sessions .chosen')
    await page.click('#clearSession')
    await page.click('#vibeConfirmClear')
    await page.waitForSelector('.historyDust canvas', { timeout: 3000 })
    await page.waitForSelector('#log .shell', { state: 'detached' })
    await page.waitForSelector('.historyDust', { state: 'detached', timeout: 4000 })
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await page.fill('#input', '!echo motion-check')
    await page.click('#send')
    await page.waitForSelector('#log .shell')
    await page.click('#clearSession')
    await page.click('#vibeConfirmClear')
    await page.waitForSelector('#log .shell', { state: 'detached' })
    assert.equal(await page.locator('.historyDust').count(), 0)
    await page.emulateMedia({ reducedMotion: 'no-preference' })
    await page.reload()
    await page.waitForSelector('#sessions .chosen')
    assert.equal(await page.innerText('#sessions .chosen'), title)
    assert.doesNotMatch(await page.textContent('#log'), /back-in-service/)
    const originalFolder = await page.getAttribute('#cwdButton', 'title')
    const project = join(realpathSync(home), 'project two')
    mkdirSync(project)
    await page.click('#newSession')
    await page.fill('#baseFolder', project)
    await page.fill('#sessionName', 'Parallel work')
    await page.click('#confirmSession')
    await page.waitForSelector('#sessions .chosen:text("Parallel work")')
    await page.waitForSelector('#introPanel')
    assert.equal(await page.getAttribute('#cwdButton', 'title'), project)
    await page.fill('#input', '!echo session-restored')
    await page.click('#send')
    await page.waitForSelector('#log .shell:has-text("session-restored")')
    await page.waitForSelector('#clearSession:enabled')
    if (process.platform === 'darwin') {
      const reserve = require('node:net').createServer().listen(0, '127.0.0.1')
      await once(reserve, 'listening')
      const port = reserve.address().port
      await new Promise((resolve) => reserve.close(resolve))
      await page.fill(
        '#input',
        `/server start ${port} echo online; exec python3 -m http.server ${port} --bind 127.0.0.1`,
      )
      await page.click('#send')
      await page.waitForSelector('#projectServer')
      await page.waitForSelector('#send:enabled')
      await page.reload()
      await page.waitForSelector('#projectServer')
      await page.click('#projectServer button:nth-of-type(2)')
      await page.waitForSelector('#log .agent:has-text("Listening")')
      await page.waitForSelector('#projectServer button:enabled')
      assert.equal((await fetch('http://127.0.0.1:' + port)).status, 200)
      console.log('PASS desktop project restart')
      await page.click('#projectServer button:first-of-type')
      await page.waitForSelector('#projectServer pre:has-text("online")')
      await page.click('#projectServer button:last-of-type')
      await page.waitForSelector('#projectServer', { state: 'detached' })
      await page.fill('#input', `/server start ${port} sleep 3; echo launch-failed; exit 7`)
      await page.click('#send')
      await page.waitForSelector('#projectServer strong:has-text("7")', { timeout: 12000 })
      await page.waitForFunction(
        () => / 7$/.test(document.querySelector('#projectServer strong')?.textContent),
        null,
        { timeout: 12000 },
      )
      await page.click('#projectServer button:first-of-type')
      await page.waitForSelector('#projectServer pre:has-text("launch-failed")')
      await page.click('#projectServer button:last-of-type')
      await page.waitForSelector('#projectServer', { state: 'detached' })
      console.log('PASS background server, reload, logs, stop and delayed exit status')
    }
    const savedId = await page.getAttribute('#sessions .chosen', 'title')
    await page.click('#manageSessions')
    await page.click('#sessionList > div:has-text("Parallel work") [data-action=archive]')
    await page.waitForSelector('#sessions .chip:nth-child(2)', { state: 'detached' })
    assert.equal(await page.innerText('#sessions .chosen'), title)
    // Start a fresh backend and page origin so memory and browser cache cannot restore the tab.
    await stop()
    await page.goto((await start()).href)
    await page.waitForSelector('#sessions .chosen')
    assert.equal(await page.innerText('#sessions .chosen'), title)
    assert.equal(await page.locator('#sessions .chip').count(), 1)
    assert.equal(await page.getAttribute('#cwdButton', 'title'), originalFolder)
    assert.doesNotMatch(await page.textContent('#log'), /session-restored/)
    await page.click('#manageSessions')
    await page.click('#archivedSessions')
    await page.click('#sessionList [data-action=restore]')
    await page.waitForSelector('#log .shell:has-text("session-restored")')
    assert.equal(await page.getAttribute('#sessions .chosen', 'title'), savedId)
    assert.equal(await page.locator('#sessions .chip').count(), 2)
    assert.equal(await page.getAttribute('#cwdButton', 'title'), project)
    await page.fill('#input', '!pwd')
    await page.click('#send')
    await page.waitForFunction(
      (dir) =>
        [...document.querySelectorAll('#log .shell pre')].some((el) =>
          el.textContent.split('\n').includes(dir),
        ),
      project,
    )
    await stop()
    await page.goto((await start()).href)
    await page.waitForSelector('#log .shell:has-text("session-restored")')
    assert.equal(await page.getAttribute('#sessions .chosen', 'title'), savedId)
    await page.click('#manageSessions')
    await page.click('#archivedSessions')
    assert.equal(await page.locator('#sessionList [data-action=restore]').count(), 0)
    await page.click('#closeManager')
    console.log('PASS archive and resume across two desktop backend restarts')
    await page.click('#logs')
    await page.waitForSelector('#eventRows .event')
    await page.fill('#logQuery', 'no-such-event')
    await page.waitForSelector('#eventRows .event', { state: 'detached' })
    await page.selectOption('#language', 'ko')
    await page.locator('nav #chat + #vibeShell:text("바이브 쉘")').click()
    await page.waitForSelector('#vibe .vsMaster')
    await page.waitForSelector('#vibeShell.active[aria-current="page"]')
    assert(await page.isVisible('aside'))
    assert((await page.locator('#vibeView').boundingBox()).height > 200)
    await page.click('#vibeMode')
    await page.waitForSelector('#vibeModeInfo:visible')
    const modes = await page.innerText('#vibeModeInfo')
    for (const label of ['완전 로컬', '하이브리드', '완전 클라우드']) assert(modes.includes(label))
    if (process.env.VIBE_SCREENSHOT)
      await page
        .locator('#vibeModeInfo')
        .screenshot({ path: 'target/vibe-shell-preview/modes-ko.png' })
    await page.keyboard.press('Escape')
    await page.waitForSelector('#vibeModeInfo', { state: 'hidden' })
    await page.click('#vibeClear')
    await page.waitForSelector('#vibeConfirm[open]')
    assert.equal(await page.evaluate(() => document.activeElement.id), 'vibeCancelClear')
    if (process.env.VIBE_SCREENSHOT)
      await page
        .locator('#vibeConfirm')
        .screenshot({ path: 'target/vibe-shell-preview/clear-ko.png' })
    await page.keyboard.press('Escape')
    await page.waitForSelector('#vibeConfirm', { state: 'hidden' })
    assert(await page.isVisible('#vibe'))
    const scale = await page.innerText('#vibeScale')
    await page.click('#vibeGoal')
    await page.keyboard.insertText('바로 입력')
    assert.equal(await page.inputValue('#vibeGoal'), '바로 입력')
    assert.equal(await page.innerText('#vibeScale'), scale)
    await page.click('#vibeMasterZoom')
    await page.click('#vibeGoal')
    assert(await page.evaluate(() => document.activeElement.id === 'vibeGoal'))
    await page.keyboard.press('Escape')
    assert.equal(await page.innerText('#vibeScale'), scale)
    for (const id of ['vibeTwo', 'vibeThree']) {
      await page.click('#' + id)
      await page.waitForSelector('#vibePickTitle:text("SSH 세션 선택")')
      assert(await page.isVisible('#vibeSources .primary'))
      await page.click('#vibePickCancel')
    }
    await page.click('#chat')
    assert(!(await page.isVisible('#vibe')))
    await page.click('#vibeShell')
    await page.click('#vibeExit')
    await page.waitForSelector('#shell.active')
    await page.click('#shell')
    await page.waitForSelector('#ssh')
    console.log('Desktop WebKit direct session and SSH panel passed')
    const latency = await page.evaluate(async () => {
      const post = async (action, fields = {}) => {
        const response = await fetch('api', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ action, ...fields }),
          signal: AbortSignal.timeout(8000),
        })
        if (!response.ok) throw Error(action + ' failed')
        return response.json()
      }
      const { active: session } = await post('sessions')
      const { active: other } = await post('new-session', { title: 'Concurrent' })
      const slow = post('run', { session, input: '!sleep 20' })
      try {
        for (let n = 0; n < 50; n++) {
          if ((await post('progress', { session })).busy) break
          await new Promise((resolve) => setTimeout(resolve, 40))
        }
        const start = performance.now()
        const fast = await post('run', { session: other, input: '!echo parallel' })
        if (!fast.ok || !(await post('progress', { session })).busy) throw Error('Session stalled')
        return Math.round(performance.now() - start)
      } finally {
        await post('cancel', { session })
        await slow
      }
    })
    console.log('PASS concurrent session during Bash wait in', latency, 'ms')
  } finally {
    try {
      await Promise.all([browser?.close(), stop()])
    } finally {
      rmSync(home, { recursive: true, force: true })
    }
  }
}
test().catch((error) => {
  console.error(
    error.name,
    'desktop test failed',
    error.stack
      .split('\n')
      .filter((l) => l.includes('test-desktop.cjs'))
      .join('\n'),
  )
  process.exitCode = 1
})
