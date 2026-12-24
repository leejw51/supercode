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
  const context = await browser.newContext({ serviceWorkers: 'block', acceptDownloads: false })
  try {
    await context.route('**/*', (route) =>
      new URL(route.request().url()).origin === target.origin ? route.continue() : route.abort(),
    )
    await context.routeWebSocket('**/*', (ws) => ws.close())
    const page = await context.newPage()
    page.setDefaultTimeout(5000)
    const problems = []
    page.on('pageerror', () => problems.push('page exception'))
    page.on('console', (m) => {
      if (m.type() === 'error') problems.push('console error')
    })
    page.on('response', (r) => {
      if (r.status() >= 400) problems.push('HTTP ' + r.status())
    })
    const response = await page.goto(target.href)
    if (!response?.ok()) throw Error('Navigation failed')
    let assertions = 0
    for (const step of spec.steps) {
      const locator = page.locator(step.selector)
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
        case 'expect':
          if (typeof step.value !== 'string' || !step.value.trim())
            throw Error('Expected visible text')
          await locator.filter({ hasText: step.value }).waitFor({ state: 'visible' })
          assertions++
          break
        default:
          throw Error('Unsupported browser action')
      }
    }
    if (!assertions || problems.length)
      throw Error(problems.slice(0, 4).join(', ') || 'Missing assertion')
    if (process.env.SUPERCODE_SCREENSHOT)
      await page.screenshot({ path: process.env.SUPERCODE_SCREENSHOT })
    return 'PASS ' + assertions + ' browser assertions'
  } finally {
    await context.close()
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
