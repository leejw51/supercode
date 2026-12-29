// Run with a disposable browser context. Only the selected loopback origin is allowed.
const { chromium } = require('playwright')
async function probe(browser, spec) {
  const target = new URL(spec.url)
  if (
    !['http:', 'https:'].includes(target.protocol) ||
    !['127.0.0.1', 'localhost', '[::1]'].includes(target.hostname) ||
    target.username ||
    target.password
  )
    throw Error('Expected a loopback URL')
  const recording = spec.video === true
  const context = await browser.newContext({
    serviceWorkers: 'block',
    acceptDownloads: false,
    ...(recording && {
      viewport: { width: 1280, height: 800 },
      recordVideo: {
        dir: require('node:path').dirname(process.env.SUPERCODE_VIDEO),
        size: { width: 1280, height: 800 },
      },
    }),
  })
  let video
  try {
    await context.route('**/*', (route) =>
      new URL(route.request().url()).origin === target.origin ? route.continue() : route.abort(),
    )
    await context.routeWebSocket('**/*', (ws) => ws.close())
    const page = await context.newPage()
    video = page.video()
    page.setDefaultTimeout(5000)
    const problems = []
    const trace = []
    let pendingDialog
    page.on('dialog', async (dialog) => {
      const expected = pendingDialog
      pendingDialog = null
      const matches =
        expected &&
        dialog.type() === expected.type &&
        (expected.message === undefined || expected.message === dialog.message())
      if (!matches) problems.push('Unexpected dialog')
      try {
        if (matches && expected.accept === true) await dialog.accept(expected.value)
        else await dialog.dismiss()
      } catch {
        problems.push('Dialog handling failed')
      }
    })
    page.on('pageerror', () => problems.push('page exception'))
    page.on('console', (m) => {
      if (m.type() === 'error') problems.push('console error')
    })
    page.on('response', (r) => {
      if (r.status() >= 400) problems.push('HTTP ' + r.status())
    })
    const response = await page.goto(target.href)
    if (!response?.ok()) throw Error('Navigation failed')
    if (!/^(text\/html|application\/xhtml\+xml)(?:;|$)/i.test(response.headers()['content-type'] || ''))
      throw Error('Expected an HTML document. Check Content-Type and server rendering.')
    if (recording) await page.waitForTimeout(650)
    let assertions = 0
    for (const [index, step] of spec.steps.entries()) {
      const started = Date.now()
      const root = step.frame ? page.frameLocator(step.frame) : page
      const locator = step.role
        ? root.getByRole(step.role, { name: step.name, exact: true })
        : root.locator(step.selector)
      pendingDialog = step.dialog
      try {
        switch (step.action) {
          case 'click':
            await locator.click()
            break
          case 'fill':
            await locator.fill(step.value)
            break
          case 'press':
            await locator.press(step.value)
            break
          case 'select':
            await locator.selectOption({ value: step.value })
            break
          case 'check':
            if (typeof step.value !== 'boolean') throw Error('Expected boolean')
            await locator.setChecked(step.value)
            break
          case 'checked':
            await locator.waitFor({ state: 'visible' })
            if (typeof step.value !== 'boolean' || (await locator.isChecked()) !== step.value)
              throw Error('Selection mismatch')
            assertions++
            break
          case 'expect':
            if (typeof step.value !== 'string' || !step.value.trim())
              throw Error('Expected visible text')
            await locator.filter({ hasText: step.value }).waitFor({ state: 'visible' })
            assertions++
            break
          case 'visible':
            await locator.waitFor({ state: 'visible' })
            assertions++
            break
          case 'value':
            await locator.waitFor({ state: 'visible' })
            if ((await locator.inputValue()) !== step.value) throw Error('Form value mismatch')
            assertions++
            break
          default:
            throw Error('Unsupported browser action')
        }
      } catch (e) {
        const reason = e.name === 'TimeoutError' ? 'Timeout' : step.action === 'checked' ? 'Selection mismatch. Check radio group names' : 'Action failed'
        throw Error(reason + ' at step ' + (index + 1))
      }
      if (pendingDialog) throw Error('Missing dialog at step ' + (index + 1))
      if (problems.length) throw Error(problems.slice(0, 4).join(', ') + ' at step ' + (index + 1))
      if (recording) await page.waitForTimeout(500)
      if (spec.trace === true)
        trace.push({ step: index + 1, action: step.action, ms: Date.now() - started })
    }
    if (!assertions || problems.length)
      throw Error(problems.slice(0, 4).join(', ') || 'Missing assertion')
    if (recording) await page.waitForTimeout(700)
    if (process.env.SUPERCODE_SCREENSHOT)
      await page.screenshot({ path: process.env.SUPERCODE_SCREENSHOT })
    return (
      'PASS ' +
      assertions +
      ' browser assertions' +
      (trace.length ? '\n' + JSON.stringify(trace) : '')
    )
  } finally {
    await context.close()
    if (video) {
      const file = await video.path()
      require('node:child_process').execFileSync('ffmpeg', [
        '-nostdin',
        '-v',
        'error',
        '-i',
        file,
        '-an',
        '-c:v',
        'libx264',
        '-preset',
        'fast',
        '-crf',
        '19',
        '-pix_fmt',
        'yuv420p',
        '-movflags',
        '+faststart',
        '-f',
        'mp4',
        '-y',
        process.env.SUPERCODE_VIDEO,
      ])
    }
  }
}
module.exports = probe
if (require.main === module || process.argv[1] === '-') {
  ;(async () => {
    const browser = await chromium.launch()
    try {
      console.log(
        await probe(browser, JSON.parse(Buffer.from(process.argv[2], 'base64').toString())),
      )
    } finally {
      await browser.close()
    }
  })().catch((e) => {
    console.error(e.message)
    process.exitCode = 1
  })
}
