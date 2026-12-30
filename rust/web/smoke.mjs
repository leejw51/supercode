// Run by make test-remote with a temporary HOME and a disposable wallet.
import { strict as assert } from 'node:assert'
import https from 'node:https'
import { credential, vaultRoot } from './vault.js'
import { mkdirSync, readFileSync } from 'node:fs'
import { generateMnemonic } from '@scure/bip39'
import { wordlist } from '@scure/bip39/wordlists/english.js'
import { sign } from './signer.js'
const home = process.env.HOME
const origin = 'https://' + process.env.SUPERCODE_BIND
const ca = readFileSync(home + '/.supercode/tls/ca.pem')
const code = readFileSync(
  readFileSync(home + '/server.log', 'utf8').match(/Owner setup file: (.+)/)[1],
  'utf8',
).trim()
const wallet = generateMnemonic(wordlist, 256)
let cookie = ''
async function post(action, fields = {}, expected = 200) {
  const response = await new Promise((resolve, reject) => {
    const req = https.request(
      origin + '/api',
      { method: 'POST', ca, headers: { origin, cookie, 'content-type': 'application/json' } },
      resolve,
    )
    req.on('error', reject)
    req.end(JSON.stringify({ action, ...fields }))
  })
  assert.equal(response.statusCode, expected, action)
  if (response.headers['set-cookie']) cookie = response.headers['set-cookie'][0].split(';')[0]
  let body = ''
  for await (const chunk of response) body += chunk
  return expected === 200 ? JSON.parse(body) : null
}
await post('state', {}, 401)
for (const action of [
  'album',
  'album-tag',
  'run-result',
  'progress-stream',
  'revise-context',
  'vibe-revise',
  'logs',
  'capture',
  'rename-tab',
  'master',
  'replace-key',
  'vault-list',
  'vault-read',
  'vault-write',
  'vault-delete',
  'models',
  'ssh-assist',
  'folders',
  'rename-session',
  'session-usage',
  'session-manager',
  'archive-session',
  'restore-session',
  'search',
  'dashboard',
  'upload',
  'record',
  'settings',
  'configure',
  'preferences',
  'appearance',
  'tag',
])
  await post(action, {}, 401)
const proof = async (words) => sign(words, (await post('challenge')).challenge)
await post('login', { ...(await proof(wallet)), code: 'invalid' }, 401)
const signed = { ...(await proof(wallet)), code }
await post('login', signed)
await post('login', signed, 401)
await post('save', { name: 'Test', body: 'Example note', tags: '#서버 #日本語' })
assert.equal((await post('search', { kind: 'note', q: '#서버' })).total, 1)
assert((await post('state')).noteTags.Test.includes('#日本語'))
assert.equal((await post('state')).notes.Test, 'Example note')
assert.equal((await post('run', { input: '!cat sample.txt' })).output.trim(), 'sample')
const prior = await post('state')
const revisionTarget = {
  session: prior.active, provider: prior.provider, index: prior.rows[0][3],
  revision: prior.revision, operation: 'rewind',
}
await post('run', { input: '!echo obsolete-draft' })
await post('revise-context', revisionTarget, 400)
const latestHistory = await post('state')
assert.equal(latestHistory.rows.length, prior.rows.length + 3)
await post('revise-context', {
  ...revisionTarget, index: latestHistory.rows[prior.rows.length][3], revision: latestHistory.revision,
})
assert.deepEqual((await post('state')).rows, prior.rows)
assert.equal((await post('search', { q: 'obsolete', kind: 'prompt' })).total, 0)
console.log('PASS stale edit rejected and session prefix restored')
const png =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII='
const { id } = await post('upload', { name: 'welcome.png', caption: 'landing mockup', data: png })
assert.equal((await post('record', { id })).data, png)
assert.equal((await post('search', { q: 'mock', kind: 'image' })).rows[0].id, id)
assert.equal((await post('dashboard')).counts.image, 1)
assert.equal((await post('search', { q: 'Example', kind: 'note' })).total, 1)
assert.equal((await post('search', { kind: 'command', limit: 1 })).rows.length, 1)
await post('logout')
await post('state', {}, 401)
await post('login', await proof(generateMnemonic(wordlist)), 401)
const altered = await proof(wallet)
altered.proof = Buffer.alloc(3309).toString('base64')
await post('login', altered, 401)
await post('login', await proof(wallet))
assert.equal((await post('challenge')).setup, false)
console.log('Web authentication, replay rejection, project notes and Bash passed')
const settings = await post('settings')
assert.deepEqual(settings.providers.map(p => p.name).sort(), [
  'claude', 'claude-cli', 'codex-cli', 'gemini', 'grok', 'grok-cli', 'ollama', 'openai',
])
assert.equal(settings.active, 'ollama')
assert.equal(settings.advisor.enabled, true)
assert.equal(settings.askExternal, true)
for (const enabled of [false, true]) {
  const advisor = { enabled, provider: 'openai', model: 'sample-model' }
  await post('configure', {
    provider: 'ollama',
    model: 'sample-model',
    advisor,
    askExternal: enabled,
    askBash: !enabled,
  })
  assert.equal((await post('settings')).askBash, !enabled)
  assert.equal((await post('settings')).askExternal, enabled)
  assert.deepEqual((await post('settings')).advisor, advisor)
}
await post('configure', { provider: 'claude', model: 'bad\nOWNER_WALLET=x', key: 'test' }, 400)
for (const provider of ['claude', 'grok', 'gemini', 'openai', 'ollama']) {
  const key = provider === 'ollama' ? '' : 'test-private-123'
  const out = await post('configure', { provider, key, model: 'sample-model' })
  assert.equal(out.active, provider)
  assert.equal(JSON.stringify(out).includes('test-private-123'), false)
  assert.equal((await post('state')).provider, provider)
  if (provider !== 'ollama') assert.equal((await post('search')).total, 0)
}
assert.equal((await post('state')).notes.Test, 'Example note')
await post('replace-key', { provider: 'openai', key: '' }, 400)
const rotated = await post('replace-key', { provider: 'openai', key: 'replacement-key' })
assert.equal(rotated.active, 'ollama')
assert(!JSON.stringify(rotated).includes('replacement-key'))
assert.equal(rotated.providers.find((x) => x.name === 'openai').saved, true)
assert.equal(
  Object.fromEntries(
    readFileSync(home + '/.supercode/settings.jsonl', 'utf8')
      .trim()
      .split('\n')
      .map((l) => JSON.parse(l)),
  ).OPENAI_API_KEY,
  'replacement-key',
)
console.log('Web setup, key rotation and provider database isolation passed')
await post('preferences', { language: 'ko', theme: 'light', layout: 'vertical' })
assert.equal((await post('appearance')).ui.language, 'ko')
const hit = (await post('search', { kind: 'image' })).rows[0]
await post('tag', { id: hit.id, tags: '#팀 #Design' })
const all = await post('search', { all: true, q: '#design #팀 mockup' })
assert.equal(all.total, 1)
assert.equal(all.rows[0].provider, 'ollama')
assert.equal((await post('record', { all: true, provider: 'ollama', id: hit.id })).data, png)
assert.equal((await post('search', { all: true, q: '#des' })).total, 0)
console.log('Preferences and application-wide hashtag search passed')

// Session IDs are scoped to the authenticated wallet, project and provider.
const initial = await post('state')
assert.match(initial.wallet, /^0x[a-f0-9]{40}$/)
async function unlock(words, challenge) {
  let key
  sign(words, challenge, (_, raw) => (key = vaultRoot(raw)))
  return key
}
const target = { host: 'example.org', port: 22, user: 'demo' }
const device = await unlock(wallet, 'one')
const box = await credential(device, initial.wallet, target)
const slot = box.slot
const encrypted = await box.seal('temporary passphrase')
const { entry } = await post('vault-write', { slot, ...encrypted })
const other = await credential(await unlock(wallet, 'two'), initial.wallet, target)
assert.equal(await other.open((await post('vault-list')).entries[0]), 'temporary passphrase')
assert(
  !readFileSync(home + '/.supercode/user/' + initial.wallet + '/vault.jsonl', 'utf8').includes(
    'temporary passphrase',
  ),
)
const admin = await credential(device, initial.wallet, target, 'sudo')
await assert.rejects(admin.open({ ...entry, slot: admin.slot }))
const stranger = await credential(
  await unlock(generateMnemonic(wordlist), 'three'),
  initial.wallet,
  target,
)
await assert.rejects(stranger.open(entry))
await post('vault-write', { slot, ...encrypted }, 400)
await post('vault-delete', { slot, version: entry.version })
assert.equal((await post('vault-read', { slot })).entry, null)
console.log('Wallet vault sync, isolation and deletion passed')
const first = initial.active
const current = { provider: initial.provider, id: first }
await post('archive-session', { ...current, provider: 'wrong' }, 400)
const replacement = await post('archive-session', current)
await post('session-usage', { session: first, provider: initial.provider }, 400)
assert.notEqual(replacement.active, first)
assert.equal(replacement.sessions.length, 1)
assert.equal((await post('session-manager')).archives[0].id, first)
assert.equal((await post('restore-session', current)).active, first)
await post('restore-session', current, 400)
const second = replacement.active
await post('rename-session', { id: second, title: 'Second' })
assert.notEqual(first, second)
assert.equal((await post('state')).rows.length, 0)
await post('switch-session', { id: 9999999 }, 400)
mkdirSync(initial.cwd + '/sub dir')
assert((await post('folders', { session: second })).dirs.includes('sub dir'))
await post('rename-session', { id: second, title: 'Parallel work', base: 'sub dir' })
await post('rename-session', { id: second, base: '../sample.txt' }, 400)
await post('rename-session', { id: second, base: '새 프로젝트/nested' })
assert(
  (await post('run', { session: second, input: 'pwd' })).output
    .trim()
    .endsWith('/새 프로젝트/nested'),
)
await post('run', { session: second, input: '!cd "../.."' })
assert.equal(
  (await post('run', { session: second, input: 'pwd' })).output.trim(),
  initial.cwd + '/sub dir',
)
assert.equal((await post('state', { session: first })).cwd, initial.cwd)
await post('run', { session: second, input: '/cd ..' })
assert.equal((await post('state', { session: second })).cwd, initial.cwd)
// Mobile tasks acknowledge immediately. Results are scoped to a single session and request.
const ticket = { session: second, provider: initial.provider, requestId: 'a'.repeat(32) }
assert.deepEqual(await post('run', { ...ticket, background: true, input: 'pwd' }), {
  pending: true,
})
await post('run-result', { ...ticket, session: first }, 400)
await post('run-result', { ...ticket, requestId: 'b'.repeat(32) }, 400)
let final
for (let n = 0; n < 100; n++) {
  final = await post('run-result', ticket)
  if (!final.pending) break
  await new Promise((resolve) => setTimeout(resolve, 20))
}
assert.equal(final.output.trim(), initial.cwd)
await post('run-result', ticket, 400)
const slow = post('run', { session: second, input: '!sleep 1; echo session-two' })
for (let n = 0; n < 50; n++) {
  if ((await post('state', { session: second })).busy) break
  await new Promise((r) => setTimeout(r, 10))
}
await post('switch-session', { id: first })
assert.equal(
  (await post('run', { session: first, input: '!echo session-one' })).output.trim(),
  'session-one',
)
assert.equal((await post('state', { session: second })).busy, true)
const clearSecond = { session: second, provider: initial.provider }
await post('clear-session', clearSecond, 400)
await post('run', { session: first, input: '/archive ' + second }, 400)
assert.equal((await slow).output.trim(), 'session-two')
await post('run', { session: first, input: '/archive ' + first }, 400)
await post('run', { session: first, input: '/archive ' + second })
assert(!(await post('state')).sessions.some((s) => s.id === second))
await post('switch-session', { id: second }, 400)
const archived = await post('run', { session: first, input: '/archives' })
assert.deepEqual(JSON.parse(archived.output), [{ id: second, title: 'Parallel work' }])
await post('run', { session: first, input: '/unarchive ' + second })
assert(JSON.stringify((await post('state', { session: second })).rows).includes('session-two'))
console.log('PASS archive, busy rejection and session restoration')
// A foreground HTTP server must survive the request without occupying the session.
{
  const { createServer } = await import('node:net')
  const reservation = createServer()
  await new Promise((resolve) => reservation.listen(0, '127.0.0.1', resolve))
  const port = reservation.address().port
  await new Promise((resolve) => reservation.close(resolve))
  const control = (input) => post('run', { session: second, input })
  const command = `/server start ${port} exec node -e "require('http').createServer((q,r)=>r.end(String(process.pid))).listen(${port},'127.0.0.1',()=>console.log('server online'))"`
  const result = await control(command)
  assert(result.local && result.ok)
  assert.match(result.output, /Listening/)
  const status = () => post('server-status', { provider: initial.provider, session: second })
  assert.equal((await status()).server.port, port)
  assert.equal((await control('!echo next')).output.trim(), 'next')
  const serverPid = async () =>
    (await fetch('http://127.0.0.1:' + port, { headers: { connection: 'close' } })).text()
  const oldPid = await serverPid()
  assert.match(oldPid, /^\d+$/)
  const oldInstance = (await status()).server.instance
  await post('run', { session: first, input: '/server restart' }, 400)
  assert.match((await control('/server restart')).output, /Listening/)
  const newPid = await serverPid()
  assert.match(newPid, /^\d+$/)
  assert.notEqual(newPid, oldPid)
  assert.notEqual((await status()).server.instance, oldInstance)
  await post('run', { session: second, input: '/server stop', serverInstance: oldInstance }, 400)
  assert.equal(await serverPid(), newPid)
  console.log('PASS project-only restart, new PID on same port and stale control rejection')
  assert.match((await control('/server logs')).output, /server online/)
  await post('run', { session: first, input: '/server stop' }, 400)
  await post('run', { session: second, input: command }, 400)
  assert.match((await control('/server status')).output, /Listening/)
  assert.match((await control('/server stop')).output, /stopped/)
  assert.equal((await status()).server, null)
  await assert.rejects(fetch('http://127.0.0.1:' + port))
  if (process.platform === 'darwin') {
    const foreground = await control('!python3 -m http.server ' + port + ' --bind 127.0.0.1')
    assert.match(foreground.output, /Listening/)
    assert.equal((await control('!echo still-responsive')).output.trim(), 'still-responsive')
    assert.equal((await fetch('http://127.0.0.1:' + port)).status, 200)
    assert.match((await control('/server stop')).output, /stopped/)
  }
  console.log('PASS background web server, next command, session isolation and stop')
}
await post('run', { session: second, input: '/pty start read value; echo received-$value' })
await post('run', { session: first, input: '/pty read' }, 400)
await post('run', { session: first, input: '/archive ' + second }, 400)
await post('run', { session: second, input: '/cd ..' }, 400)
await post('switch-session', { id: second })
await post('run', { session: second, input: '/pty send local-only-42' })
await post('switch-session', { id: first })
let terminalOutput = ''
for (let n = 0; n < 60; n++) {
  terminalOutput = (await post('run', { session: second, input: '/pty read' })).output
  if (terminalOutput.includes('received-local-only-42')) break
  await new Promise((r) => setTimeout(r, 50))
}
assert.match(terminalOutput, /received-local-only-42/)
await post('run', { session: second, input: '/pty stop' })
assert(!JSON.stringify((await post('state', { session: second })).rows).includes('local-only-42'))
console.log('PASS project PTY replay across sessions and history exclusion')
assert(!JSON.stringify((await post('state')).rows).includes('session-two'))
const destination = { host: 'build.example', port: 22, user: 'dev', label: 'Build' }
await post('favorite', { ...destination, password: 'ignored-test-data' })
const favorites = await post('favorites')
assert.equal(favorites.rows.length, 1)
assert(!JSON.stringify(favorites).includes('ignored-test-data'))
const a = (await post('open-tab', destination)).rows[0]
const b = (await post('open-tab', destination)).rows[0]
assert.notEqual(a.id, b.id)
await post('select-tab', { id: a.id })
await post('logout')
for (const action of ['sessions', 'favorites', 'tabs', 'open-tab', 'new-session'])
  await post(action, {}, 401)
await post('login', await proof(wallet))
assert.equal((await post('state')).active, first)
assert.equal((await post('tabs')).rows[0].id, a.id)
assert.equal((await post('favorites')).rows.length, 1)
const folder = home + '/.supercode/user/' + initial.wallet + '/'
assert.deepEqual(
  JSON.parse(readFileSync(folder + 'ssh-favorites.jsonl', 'utf8')),
  favorites.rows[0],
)
assert(readFileSync(folder + 'ollama-' + second + '.jsonl', 'utf8').includes('session-two'))
await post('clear-session', { provider: initial.provider }, 400)
await post('clear-session', { ...clearSecond, provider: 'wrong' }, 400)
await post('clear-session', clearSecond)
assert.equal(readFileSync(folder + 'ollama-' + second + '.jsonl', 'utf8'), '')
assert.deepEqual((await post('state', { session: second })).rows, [])
assert(JSON.stringify((await post('state', { session: first })).rows).includes('session-one'))
console.log('PASS session clear, sibling history and transcript isolation')
assert.equal((await post('close-tab', { id: b.id })).rows.length, 1)
assert.equal((await post('unfavorite', { id: favorites.rows[0].id })).rows.length, 0)
console.log('Concurrent sessions, wallet JSONL, SSH tabs and password exclusion passed')

await post('test-password-secret', { password: 'secret-marker', words: wallet }, 400)
const audit = readFileSync(home + '/.supercode/logs/events.jsonl', 'utf8')
for (const secret of [
  code,
  wallet,
  'secret-marker',
  'test-password-secret',
  'replacement-key',
  'test-private-123',
  'temporary passphrase',
])
  assert(!audit.includes(secret))
assert(
  audit
    .trim()
    .split('\n')
    .some((l) => JSON.parse(l).fields.event === 'replace-key'),
)

assert((await post('logs')).rows.some((r) => r.event === 'replace-key'))
await post('rename-tab', { id: a.id, label: '한글 세션' })
assert.equal((await post('tabs')).rows[0].label, '한글 세션')
const master = (await post('master')).active
assert.notEqual(master, first)
await post('archive-session', { provider: initial.provider, id: master }, 400)
assert.equal((await post('state')).active, master)
assert.equal((await post('master')).active, master)
await post('switch-session', { id: first })
async function fileRequest(path, data, range, status = 200, auth = cookie) {
  const response = await new Promise((resolve, reject) => {
    const headers = { cookie: auth, origin }
    if (range) headers.range = range
    const req = https.request(
      origin + path,
      { ca, headers, method: data ? 'POST' : 'GET' },
      resolve,
    )
    req.on('error', reject)
    req.end(data)
  })
  const chunks = []
  for await (const chunk of response) chunks.push(chunk)
  assert.equal(response.statusCode, status, path)
  return Buffer.concat(chunks)
}
const upload = async (name, data) =>
  JSON.parse(
    await fileRequest('/album?' + new URLSearchParams({ name, tags: '#앨범 #Demo' }), data),
  ).id
const video = await upload('sample.mp4', Buffer.alloc(13 * 1024 * 1024, 7))
const book = await upload('book.txt', Buffer.from('chapter one '.repeat(99000) + 'uniquephrase'))
const text = await upload('idea.md', Buffer.from('한글 메모'))
assert.equal((await post('album', { q: 'uniquephrase #앨범' })).rows[0].id, book)
assert.equal((await post('album', { q: '#demo' })).rows.length, 3)
assert.equal((await fileRequest('/album/' + text)).toString(), '한글 메모')
assert.deepEqual(
  await fileRequest('/album/' + video, null, 'bytes=65535-65542', 206),
  Buffer.alloc(8, 7),
)
await fileRequest('/album/' + video, null, 'bytes=15000000-', 416)
await fileRequest('/album/' + video, null, null, 401, '')
if (process.env.SUPERCODE_TEST_MP4 === '1') {
  const { createServer } = await import('node:http')
  const page = createServer((q, r) => {
    r.setHeader('Content-Type', 'text/html')
    r.end(
      `<style>body{background:#0a121d;color:#ddf6ff;font:36px system-ui;display:grid;place-content:center;gap:32px}small{font:20px monospace;color:#56efc4;letter-spacing:3px}main{font-weight:700;width:650px}button{background:#56efc4;border:none;border-radius:14px;padding:20px;font:bold 24px system-ui}</style><small>SUPERCODE  /  BROWSER TEST</small><main>Ready to run</main><button onclick="document.querySelector('main').textContent='Done · 3 checks passed';this.textContent='✓ Verified'">Run checks</button>`,
    )
  })
  await new Promise((resolve) => page.listen(0, '127.0.0.1', resolve))
  try {
    const spec = {
      url: 'http://127.0.0.1:' + page.address().port,
      video: true,
      browserCache: true,
      trace: true,
      steps: [
        { action: 'expect', selector: 'main', value: 'Ready to run' },
        { action: 'click', selector: 'button' },
        { action: 'expect', selector: 'main', value: 'Done' },
        { action: 'expect', selector: 'button', value: 'Verified' },
      ],
    }
    const target = { session: first, provider: initial.provider }
    const job = post('run', { ...target, input: '/ui-probe ' + JSON.stringify(spec) })
    for (let attempt = 0; attempt < 80; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, 50))
      const { approval } = await post('progress', target)
      if (!approval) continue
      assert.match(approval.command, /MP4/)
      await post('approve-bash', { ...target, approval: approval.id, allow: true })
      break
    }
    const result = await job
    assert(result.ok, result.output)
    assert.equal(result.recordings.length, 1)
    const path = '/album/' + result.recordings[0].id
    await fileRequest(path, null, null, 401, '')
    assert.equal((await fileRequest(path, null, 'bytes=4-7', 206)).toString(), 'ftyp')
    const mp4 = await fileRequest(path)
    assert(mp4.indexOf('moov') > 0 && mp4.indexOf('moov') < mp4.indexOf('mdat'))
    const { webkit } = await import('playwright')
    const browser = await webkit.launch()
    try {
      const context = await browser.newContext({ ignoreHTTPSErrors: true })
      const split = cookie.indexOf('=')
      await context.addCookies([
        { name: cookie.slice(0, split), value: cookie.slice(split + 1), url: origin, secure: true },
      ])
      const tab = await context.newPage()
      await tab.goto(origin + '/manifest.webmanifest')
      await tab.setContent('<video muted playsinline src="' + path + '"></video>')
      await tab.waitForFunction(() => document.querySelector('video').readyState >= 2, null, {
        timeout: 6000,
      })
      await tab.evaluate(() => document.querySelector('video').play())
      await tab.waitForFunction(() => document.querySelector('video').currentTime > 0.3, null, {
        timeout: 6000,
      })
      console.log('WebKit authenticated MP4 playback passed')
    } finally {
      await browser.close()
    }
    if (process.env.SUPERCODE_TEST_MP4_OUTPUT) {
      const { writeFileSync } = await import('node:fs')
      writeFileSync(process.env.SUPERCODE_TEST_MP4_OUTPUT, mp4, { flag: 'wx' })
    }
    console.log(
      'Approved Playwright MP4, authenticated download, seeking and anonymous denial passed',
    )
  } finally {
    page.close()
  }
}
await post('album-tag', { id: video, tags: '#favorite' })
assert.equal((await post('album', { q: '#favorite sample' })).rows[0].id, video)
assert.equal(readFileSync(folder + 'files/' + book).length > 1048576, true)
assert.throws(() => readFileSync(folder + 'files/' + text))
assert.equal(JSON.parse(await fileRequest('/manifest.webmanifest')).name, 'SUPERCODE')
assert((await fileRequest('/fonts/GalmuriMono11.woff2')).length > 1000)
console.log('Master, SSH rename, audit, PWA, album and streaming ranges passed')

// Optional large streaming check. Keep memory bounded on both ends.
if (process.env.SUPERCODE_TEST_LARGE === '1') {
  const chunk = Buffer.alloc(1024 * 1024, 42)
  const id = await new Promise((resolve, reject) => {
    const req = https.request(
      origin + '/album?name=large.mp4',
      { method: 'POST', ca, headers: { origin, cookie, 'content-length': 500 * chunk.length } },
      (res) => {
        let result = ''
        res.on('data', (part) => (result += part))
        res.on('end', () =>
          res.statusCode === 200
            ? resolve(JSON.parse(result).id)
            : reject(Error('large upload failed')),
        )
      },
    )
    req.on('error', reject)
    let n = 0
    function write() {
      while (n < 500) {
        n++
        if (!req.write(chunk)) {
          req.once('drain', write)
          return
        }
      }
      req.end()
    }
    write()
  })
  assert.deepEqual(
    await fileRequest('/album/' + id, null, 'bytes=-256', 206),
    Buffer.alloc(256, 42),
  )
  console.log('500 MiB upload and seek passed')
}
