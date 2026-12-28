// Opt-in local test. Do not pass through provider keys or a real user profile.
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const { once } = require('node:events')
const fs = require('node:fs')
const { resolve, join } = require('node:path')
const { createInterface } = require('node:readline')
const { webkit } = require('playwright')
const wait = (ms) => new Promise((r) => setTimeout(r, ms))

async function test() {
  assert(!process.env.CI && !process.env.GITHUB_ACTIONS, 'Local test only')
  const root = fs.mkdtempSync(resolve(__dirname, '../target/live-project-'))
  const work = join(root, 'app')
  const home = join(root, 'home')
  fs.mkdirSync(work)
  fs.mkdirSync(home)
  console.log('Demo:', work)
  const backend = spawn(
    resolve(__dirname, '../target/debug/supercode'),
    ['--provider', 'ollama', '--desktop'],
    {
      cwd: work,
      env: {
        PATH: process.env.PATH,
        HOME: home,
        RUSTUP_HOME: process.env.RUSTUP_HOME || join(require('node:os').homedir(), '.rustup'),
        LANG: 'en_US.UTF-8',
        SUPERCODE_ADVISOR: 'off',
        SUPERCODE_MAX_REQUESTS: '10',
        OLLAMA_MODEL: 'muse-glimmer-1.5:30b',
        SUPERCODE_IMAGES: '0',
      },
      stdio: ['pipe', 'pipe', 'ignore'],
    },
  )
  const exited = once(backend, 'exit')
  let browser, api, timer
  try {
    const line = await createInterface({ input: backend.stdout })[Symbol.asyncIterator]().next()
    assert(!line.done, 'Backend startup failed')
    const url = new URL(line.value)
    api = async (action, fields = {}) => {
      const res = await fetch(new URL('api', url), {
        method: 'POST',
        headers: { origin: url.origin, 'Content-Type': 'application/json' },
        body: JSON.stringify({ action, ...fields }),
        signal: AbortSignal.timeout(action === 'run' ? 600000 : 8000),
      })
      if (!res.ok) throw Error(action + ' ' + res.status + ' ' + (await res.text()).slice(0, 250))
      return res.json()
    }
    const state = await api('state')
    console.log('Model:', state.provider, state.model)
    assert.equal(state.provider, 'ollama')
    assert.match(state.model, /glimmer/)
    const run = async (input) => {
      const result = await api('run', { input })
      assert(result.ok, result.output?.slice(-300))
      return result.output
    }
    const reserve = require('node:net').createServer().listen(0, '127.0.0.1')
    await once(reserve, 'listening')
    const port = reserve.address().port
    await new Promise((r) => reserve.close(r))
    const base = 'http://127.0.0.1:' + port
    timer = setInterval(async () => {
      try {
        const progress = await api('progress')
        console.log('Agent:', progress.label, fs.readdirSync(work).join(', '))
      } catch {}
    }, 15000)
    const answer = await run(
      `Create a tiny working full stack demo in this empty folder. Write main.rs as a Rust std-only HTTP backend (no Cargo), and index.html as a polished dark teal frontend titled Pulse. Bind 127.0.0.1 on a port given as first CLI argument. GET / serves the page. GET /api/status returns JSON {"pid":123} with the actual process id. The page must have a button id="check" that fetches /api/status on click and shows the PID inside id="result". Use connection close. Add a Makefile with make run PORT=... that compiles then runs in foreground, and make test. Write all three files now with a single Bash heredoc step, verify with make test, then finish. Do not leave any server running. No external dependencies. Keep the implementation concise. Do not use any deletion commands (even in the Makefile), clean targets, background tasks or shell traps. Use rustc --test for make test.`,
    )
    clearInterval(timer)
    console.log('Agent response:', answer.slice(0, 240))
    for (const file of ['main.rs', 'index.html', 'Makefile'])
      assert(fs.statSync(join(work, file)).isFile())
    browser = await webkit.launch()
    const page = await browser.newPage({ viewport: { width: 1024, height: 680 } })
    page.setDefaultTimeout(6000)
    await page.route('**/*', (route) =>
      new URL(route.request().url()).origin === base ? route.continue() : route.abort(),
    )
    const errors = []
    page.on('pageerror', (e) => errors.push(e.message))
    const check = async (stage) => {
      let response
      for (let i = 0; i < 50; i++) {
        try {
          response = await fetch(base + '/api/status', { signal: AbortSignal.timeout(1300) })
          break
        } catch {
          await wait(200)
        }
      }
      assert(response?.ok, 'API did not respond')
      const { pid } = await response.json()
      assert(Number.isInteger(pid) && pid > 0)
      await page.goto(base)
      await page.click('#check')
      await page.waitForFunction(
        (p) => document.querySelector('#result')?.textContent.includes(String(p)),
        pid,
      )
      assert.deepEqual(errors, [])
      await page.screenshot({ path: join(root, stage + '.png') })
      console.log(stage, 'PASS', base, 'PID', pid, 'API + UI')
      return pid
    }
    console.log(await run('/server start ' + port + ' make run PORT=' + port))
    const before = await check('start')
    assert.equal((await run('!echo responsive')).trim(), 'responsive')
    console.log(await run('/server restart'))
    const after = await check('restart')
    assert.notEqual(before, after)
    assert.throws(() => process.kill(before, 0), { code: 'ESRCH' })
    console.log(await run('/server stop'))
    assert.throws(() => process.kill(after, 0), { code: 'ESRCH' })
    await assert.rejects(
      fetch(base, { signal: AbortSignal.timeout(2000) }),
      (e) => e.cause?.code === 'ECONNREFUSED',
    )
    assert.equal((await api('state')).server, null)
    console.log('PASS stopped, port closed and Supercode responsive')
  } finally {
    clearInterval(timer)
    if (browser) await browser.close()
    if (api) await api('run', { input: '/server stop' }).catch(() => {})
    backend.stdin.end()
    const kill = setTimeout(() => backend.kill(), 5000)
    await exited
    clearTimeout(kill)
  }
}
test().catch((e) => {
  console.error(e.message)
  process.exitCode = 1
})
