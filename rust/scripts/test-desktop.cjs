// Use a disposable home so neither the local owner nor any provider keys are used.
const { webkit } = require('playwright')
const { spawn } = require('node:child_process')
const { createInterface } = require('node:readline')
const { once } = require('node:events')
const { mkdtempSync, rmSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { resolve, join } = require('node:path')
const assert = require('node:assert/strict')

async function test() {
  const home = mkdtempSync(join(tmpdir(), 'supercode-test-'))
  const backend = spawn(resolve(process.argv[2] || 'target/debug/supercode'), ['--desktop'], {
    cwd: home,
    env: { HOME: home, PATH: process.env.PATH },
    stdio: ['pipe', 'pipe', 'ignore'],
  })
  const exited = once(backend, 'exit')
  let browser
  try {
    const lines = createInterface({ input: backend.stdout })[Symbol.asyncIterator]()
    const url = new URL((await lines.next()).value)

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
    assert.equal(await page.isVisible('#taskProgress'), false)
    await page.fill('#input', '!sleep 1')
    await page.click('#send')
    await page.waitForSelector('#taskProgress')
    await page.waitForSelector('#taskProgress', { state: 'hidden' })
    for (const key of ['Control+c', 'Control+z', 'button']) {
      await page.fill('#input', '!sleep 30')
      await page.click('#send')
      await page.waitForFunction(
        () => document.querySelector('#taskStatus').textContent === 'Running Bash',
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
    if (process.env.VIBE_SCREENSHOT) await page.locator('#vibeModeInfo').screenshot({path:'target/vibe-shell-preview/modes-ko.png'})
    await page.keyboard.press('Escape')
    await page.waitForSelector('#vibeModeInfo', { state: 'hidden' })
    await page.click('#vibeClear')
    await page.waitForSelector('#vibeConfirm[open]')
    assert.equal(await page.evaluate(() => document.activeElement.id), 'vibeCancelClear')
    if (process.env.VIBE_SCREENSHOT) await page.locator('#vibeConfirm').screenshot({path:'target/vibe-shell-preview/clear-ko.png'})
    await page.keyboard.press('Escape')
    await page.waitForSelector('#vibeConfirm', {state:'hidden'})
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
  } finally {
    backend.stdin.end()
    if (browser) await browser.close()
    const timer = setTimeout(() => backend.kill('SIGKILL'), 5000)
    const [status] = await exited
    clearTimeout(timer)
    rmSync(home, { recursive: true, force: true })
    assert.equal(status, 0)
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
