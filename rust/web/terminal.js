import { fitVisible } from './terminal-fit.js'
import { confirmClear } from './vibe-controls.js'
import { vibeShell } from './vibe.js'
import { bindIME } from './ime.js'
import { credential, vaultRoot, slotKey } from './vault.js'
import { UnicodeGraphemesAddon } from '@xterm/addon-unicode-graphemes'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import '@xterm/xterm/css/xterm.css'
const el = (id) => document.getElementById(id)
const encoder = new TextEncoder()
const tabs = new Map()
let wallet, active, promptTab
const identity = (t) => t.user + '@' + t.host + ':' + t.port
const vaultId = (t) =>
  'supercode.ssh.' + JSON.stringify([wallet, t.user, t.host.toLowerCase(), t.port])
const saved = (t) => {
  try {
    return localStorage.getItem(vaultId(t))
  } catch {
    return null
  }
}

// Also used to read pre-vault passwords during explicit migration.
let device
const deviceKey = () => (device ??= loadDeviceKey())
async function loadDeviceKey() {
  const fresh = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, [
    'encrypt',
    'decrypt',
  ])
  return new Promise((resolve, reject) => {
    const req = indexedDB.open('supercode-device', 1)
    req.onupgradeneeded = () => req.result.createObjectStore('keys')
    req.onerror = () => reject(req.error)
    req.onsuccess = () => {
      const db = req.result
      const tx = db.transaction('keys', 'readwrite')
      const store = tx.objectStore('keys')
      const read = store.get('ssh')
      read.onsuccess = () => {
        if (read.result) return
        // WebKit private contexts may reject CryptoKey cloning synchronously.
        // Use the existing in-memory vault fallback, never export the key.
        try {
          store.put(fresh, 'ssh')
        } catch (error) {
          reject(error)
          tx.abort()
        }
      }
      tx.oncomplete = () => {
        db.close()
        resolve(read.result || fresh)
      }
      tx.onabort = () => {
        db.close()
        reject(tx.error)
      }
    }
  })
}
// Persist only encrypted credentials. Keep the non-exportable device
// key in IndexedDB and separate this use from the SSH vault by authenticated data.
const rememberKey = 'supercode.login.v1'
const loginParams = (iv) => ({
  name: 'AES-GCM',
  iv,
  additionalData: encoder.encode(JSON.stringify([rememberKey, location.origin])),
})
window.forgetLogin = () => localStorage.removeItem(rememberKey)
window.rememberWallet = async (words) => {
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const raw = encoder.encode(words)
  try {
    const data = await crypto.subtle.encrypt(loginParams(iv), await deviceKey(), raw)
    localStorage.setItem(rememberKey, JSON.stringify({ iv: [...iv], data: [...new Uint8Array(data)] }))
  } finally {
    raw.fill(0)
  }
}
window.signRemembered = async (challenge, receiveVault) => {
  if (challenge.split('\n')[1] !== 'Authorize Bash access at ' + location.origin)
    throw Error('Login origin mismatch')
  const saved = localStorage.getItem(rememberKey)
  if (!saved) return
  try {
    const { iv, data } = JSON.parse(saved)
    const bytes = new Uint8Array(
      await crypto.subtle.decrypt(loginParams(new Uint8Array(iv)), await deviceKey(), new Uint8Array(data)),
    )
    try {
      if (saved === localStorage.getItem(rememberKey))
        return window.sign(new TextDecoder().decode(bytes), challenge, receiveVault)
    } finally {
      bytes.fill(0)
    }
  } catch {
    // A missing device key or damaged ciphertext requires manual sign-in.
    if (saved === localStorage.getItem(rememberKey)) window.forgetLogin()
  }
}
let root, staged, sessionTag, lockTimer
const cache = 'supercode.ssh.session.v1'
window.stageVault = (material) => {
  staged = material
}
window.lockVault = () => {
  clearTimeout(lockTimer)
  clearCopies()
  staged?.key.fill(0)
  root = staged = sessionTag = null
  try {
    sessionStorage.removeItem(cache)
  } catch {}
}
window.resumeVault = async (address, tag) => {
  if (sessionTag === tag && !staged) return
  const material = staged
  staged = null
  sessionTag = tag
  root = null
  const aad = encoder.encode(JSON.stringify([cache, address, tag]))
  let raw
  try {
    if (material) {
      if (material.address !== address) throw Error('Wrong wallet')
      raw = material.key
      const iv = crypto.getRandomValues(new Uint8Array(12))
      try {
        const encrypted = await crypto.subtle.encrypt(
          { name: 'AES-GCM', iv, additionalData: aad },
          await deviceKey(),
          raw,
        )
        if (tag === sessionTag)
          sessionStorage.setItem(
            cache,
            JSON.stringify({ iv: [...iv], data: [...new Uint8Array(encrypted)] }),
          )
      } catch {} // Private browsing can still use the in-memory key.
    } else {
      const { iv, data } = JSON.parse(sessionStorage.getItem(cache))
      raw = new Uint8Array(
        await crypto.subtle.decrypt(
          { name: 'AES-GCM', iv: new Uint8Array(iv), additionalData: aad },
          await deviceKey(),
          new Uint8Array(data),
        ),
      )
    }
    const key = await vaultRoot(raw)
    if (sessionTag === tag) {
      root = key
      warmCache(key).catch(() => {})
      clearTimeout(lockTimer)
      lockTimer = setTimeout(window.lockVault, 3600000)
    }
  } catch {
    try {
      sessionStorage.removeItem(cache)
    } catch {}
  } finally {
    material?.key.fill(0)
    raw?.fill(0)
  }
}
const prefix = 'supercode.vault.cache.'
function clearCopies() {
  try {
    for (const k of Object.keys(localStorage)) if (k.startsWith(prefix)) localStorage.removeItem(k)
  } catch {}
}
function copyParams(entry, iv) {
  return {
    name: 'AES-GCM',
    iv,
    additionalData: encoder.encode(JSON.stringify([sessionTag, entry.slot, entry.version])),
  }
}
async function cachePassword(entry, password) {
  const tag = sessionTag
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const raw = encoder.encode(password)
  try {
    const encrypted = await crypto.subtle.encrypt(copyParams(entry, iv), await deviceKey(), raw)
    if (tag && tag === sessionTag)
      localStorage.setItem(
        prefix + entry.slot,
        JSON.stringify({ iv: [...iv], bytes: [...new Uint8Array(encrypted)] }),
      )
  } finally {
    raw.fill(0)
  }
}
async function warmCache(key) {
  const { entries } = await api('vault-list')
  if (root !== key) return
  clearCopies()
  for (const entry of entries) {
    if (root !== key) return
    try {
      const box = await slotKey(key, entry.slot)
      const password = await box.open(entry)
      if (root === key) await cachePassword(entry, password)
    } catch {} // A damaged entry must not prevent access to the rest of the vault.
  }
}
async function unlockPassword({ box, entry }) {
  try {
    const { iv, bytes } = JSON.parse(localStorage.getItem(prefix + entry.slot))
    const raw = new Uint8Array(
      await crypto.subtle.decrypt(
        copyParams(entry, new Uint8Array(iv)),
        await deviceKey(),
        new Uint8Array(bytes),
      ),
    )
    try {
      return new TextDecoder().decode(raw)
    } finally {
      raw.fill(0)
    }
  } catch {
    const password = await box.open(entry)
    await cachePassword(entry, password).catch(() => {})
    return password
  }
}
async function readEntry(t, purpose = 'password') {
  if (!root) return null
  const box = await credential(root, wallet, t, purpose)
  const { entry } = await api('vault-read', { slot: box.slot })
  if (purpose === 'password') {
    t.synced = !!entry
    if (t === active) el('forget').hidden = !entry && !saved(t)
  } else {
    t.sudoSaved = !!entry
    if (t === active) el('forgetAdmin').hidden = !entry
  }
  return { box, entry, purpose }
}
async function storeEntry(t, record, value) {
  if (!root || !record) throw Error('Vault locked')
  const { box, entry } = record
  const fields = await box.seal(value)
  const result = await api('vault-write', {
    slot: box.slot,
    version: entry?.version ?? null,
    ...fields,
  })
  await cachePassword(result.entry, value).catch(() => {})
  if (record.purpose === 'sudo') {
    t.sudoSaved = true
    return
  }
  t.synced = true
  try {
    localStorage.removeItem(vaultId(t))
  } catch {}
}
async function recall(t) {
  const { iv, data } = JSON.parse(saved(t))
  const plain = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: new Uint8Array(iv), additionalData: encoder.encode(vaultId(t)) },
    await deviceKey(),
    new Uint8Array(data),
  )
  return new TextDecoder().decode(plain)
}
function dismiss() {
  promptTab = null
  el('sshSecret').value = ''
  el('rememberSSH').checked = false
  el('migrateSSH').checked = false
  el('sshPrompt').close()
}
function ask(t, grid = false) {
  if (!t?.prompt || el('ssh').hidden || el('sshPrompt').open) return
  if (!grid && (t !== active || vibe.visible())) return
  promptTab = t
  const { kind, prompt } = t.prompt
  const canSave = kind === 'password' || kind === 'sudo'
  const useSaved = !!t.prompt.record?.entry || (kind === 'password' && !!saved(t))
  el('loginForSudo').hidden = kind !== 'sudo' || !t.prompt.login?.entry || useSaved
  el('migrationRow').hidden = !useSaved || !!t.prompt.record?.entry || !t.prompt.record
  const slot = vibe.visible() ? vibe.number(t) : 0
  el('sshIdentity').textContent =
    (slot ? 'Node ' + String(slot).padStart(2, '0') + ' · ' : '') + identity(t)
  el('challengeText').textContent = prompt
  el('verifyHost').hidden = kind !== 'confirm'
  el('secretEntry').hidden = kind === 'confirm' || useSaved
  el('rememberRow').hidden = !canSave || !t.prompt.record
  el('differentSecret').hidden = !useSaved
  el('approvePrompt').textContent =
    kind === 'confirm'
      ? 'Trust host'
      : useSaved
        ? kind === 'sudo'
          ? 'Approve sudo'
          : 'Use saved password'
        : 'Continue'
  el('promptWarning').textContent =
    canSave && !t.prompt.record && wallet !== 'desktop'
      ? 'Vault unavailable. Sign in again to unlock or enter a password manually.'
      : ''
  el('sshPrompt').showModal()
  window.slideIn(el('sshPrompt'))
  if (!el('secretEntry').hidden) el('sshSecret').focus()
  else el('dismissPrompt').focus()
}
el('differentSecret').onclick = () => {
  el('differentSecret').hidden = true
  el('migrationRow').hidden = true
  el('secretEntry').hidden = false
  el('approvePrompt').textContent = 'Continue'
  el('sshSecret').focus()
}
el('sshSecret').onkeydown = (e) => {
  if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) el('approvePrompt').click()
}
el('approvePrompt').onclick = () => approve(false)
el('loginForSudo').onclick = () => approve(true)
async function approve(login) {
  const t = promptTab,
    request = t?.prompt
  if (!request || el('approvePrompt').disabled) return
  const button = el('approvePrompt')
  button.disabled = el('loginForSudo').disabled = true
  try {
    let value = el('sshSecret').value
    if (request.kind === 'confirm') value = 'yes'
    else if (login || !el('differentSecret').hidden) {
      const record = login ? request.login : request.record
      if (record?.entry) {
        const latest = await readEntry(t, record.purpose)
        if (!latest?.entry || latest.entry.version !== record.entry.version)
          throw Error('Vault changed')
        value = await unlockPassword(latest)
      } else {
        value = await recall(t)
        if (el('migrateSSH').checked) await storeEntry(t, record, value)
      }
    } else if (request.record && el('rememberSSH').checked && value) {
      await storeEntry(t, request.record, value)
    }
    if (promptTab !== t || request !== t.prompt || t.ws?.readyState !== 1) return
    t.ws.send(JSON.stringify({ reply: request.id, value }))
    t.prompt = null
    dismiss()
    render()
    if (!vibe.visible()) t.term.focus()
  } catch {
    el('promptWarning').textContent =
      'Vault unavailable or changed. Reconnect or enter a password without saving.'
  } finally {
    button.disabled = el('loginForSudo').disabled = false
  }
}
function cancel() {
  const t = promptTab
  dismiss()
  if (t?.prompt?.interactive) {
    t.ws?.send(JSON.stringify({ reply: t.prompt.id, manual: true }))
    t.prompt = null
    focus()
  } else if (t) {
    api('disconnect', { id: t.id }).catch(warn)
    disconnect(t)
  }
  render()
}
el('dismissPrompt').onclick = cancel
el('sshPrompt').oncancel = (e) => {
  e.preventDefault()
  cancel()
}
el('forget').onclick = () => forget('password')
el('forgetAdmin').onclick = () => forget('sudo')
async function forget(purpose) {
  const t = active
  if (!t || !confirm('Forget the saved password on all devices?')) return
  try {
    const record = await readEntry(t, purpose)
    if (!record) throw Error('Sign in again to unlock the vault.')
    if (record.entry)
      await api('vault-delete', { slot: record.box.slot, version: record.entry.version })
    try {
      localStorage.removeItem(prefix + record.box.slot)
      if (purpose === 'password') localStorage.removeItem(vaultId(t))
    } catch {}
    for (const tab of tabs.values())
      if (vaultId(tab) === vaultId(t)) tab[purpose === 'sudo' ? 'sudoSaved' : 'synced'] = false
    render()
  } catch (e) {
    warn(e)
  }
}
let fromGrid = false
async function openGrid(source, side) {
  const { rows } = await api('grid-tabs', { id: source.id, side })
  if (tabs.get(source.id) !== source) return []
  const group = rows.map((row) => tabs.get(row.id) || addTab(row))
  for (const t of group) {
    if (!t.ws) connect(t, false, true)
  }
  return group.map((t) => t.id)
}
// Opening the browser socket does not mean the remote shell is authenticated.
async function ensureConnected(group, current) {
  const sockets = group.map((t) => {
    if (!t.ws || t.ws.readyState > 1) connect(t, false, true)
    return t.ws
  })
  const deadline = Date.now() + 120000
  while (current()) {
    if (group.some((t, i) => tabs.get(t.id) !== t || t.ws !== sockets[i] || t.ws.readyState > 1))
      throw Error('SSH connection interrupted. Click Offline to retry.')
    const waiting = group.find((t) => t.prompt)
    if (waiting) ask(waiting, true)
    else if (group.every((t) => t.ready && t.ws.readyState === 1)) return
    if (Date.now() >= deadline) throw Error('SSH login timed out. Please retry.')
    await new Promise((resolve) => setTimeout(resolve, 100))
  }
  throw Error('SSH selection changed. Please retry.')
}
function defaultFolder(t, onlyHome = false) {
  if (t.admin || t.prompt || !t.ready || t.ws?.readyState !== 1 || t.folderRequest)
    return Promise.resolve(false)
  return new Promise((resolve) => {
    const request = crypto.getRandomValues(new Uint32Array(1))[0]
    const finish = (ok) => {
      clearTimeout(timer)
      t.folderRequest = null
      resolve(ok)
    }
    const timer = setTimeout(() => finish(false), 8000)
    t.folderRequest = { request, finish }
    t.ws.send(JSON.stringify({ vibeHome: request, onlyHome }))
  })
}
window.confirmSessionClear = (label) => confirmClear('session', label)
const vibe = vibeShell(
  tabs,
  (t) => {
    fromGrid = true
    active = t
    expand(true)
    syncStatus(t)
    if (!t.ws) connect(t)
    else {
      render()
      focus()
    }
    api('select-tab', { id: t.id }).catch(warn)
  },
  openGrid,
  ensureConnected,
  defaultFolder,
  (t) => {
    if (!t.admin && !t.ws) connect(t, false, true)
  },
  closeNode,
)
window.showVibe = () => vibe.show(active)
window.hideVibe = () => {
  if (vibe.visible()) vibe.hide()
}
el('vibeOpen').onclick = () => el('vibeShell').click()
el('duplicateTab').onclick = async () => {
  const source = active
  if (!source || tabs.size >= 64) return
  const b = el('duplicateTab')
  b.disabled = true
  try {
    const { rows } = await api('duplicate-tab', { id: source.id })
    if (tabs.get(source.id) !== source) return
    const t = addTab(rows[0])
    syncStatus(t)
    connect(t)
  } catch (e) {
    warn(e)
  } finally {
    b.disabled = tabs.size >= 64
  }
}
function send(t, text) {
  if (t.ws?.readyState !== 1 || t.prompt) return
  vibe.pulse(t, true)
  const bytes = encoder.encode(text)
  for (let i = 0; i < bytes.length; i += 16384) t.ws.send(bytes.subarray(i, i + 16384))
}
function disconnect(t) {
  clearTimeout(t.retry)
  clearTimeout(t.folderTimer)
  if (promptTab === t) dismiss()
  const ws = t.ws
  t.ws = null
  t.prompt = null
  ws?.close()
  t.term?.dispose()
  t.term = t.fit = null
  t.panel.remove()
  t.panel.replaceChildren()
}
function focus() {
  if (
    !vibe.visible() &&
    !el('ssh').hidden &&
    active?.term &&
    !document.querySelector('dialog[open]') &&
    document.activeElement !== el('imeText')
  ) {
    fitVisible(active.panel, active.fit)
    if (!active.prompt) active.term.focus()
  }
}
function syncStatus(t) {
  Promise.all([readEntry(t), readEntry(t, 'sudo')]).catch(warn)
}
function render() {
  const list = el('connections')
  list.replaceChildren()
  const counts = new Map()
  for (const t of tabs.values()) {
    if (t.panel.parentElement === el('pty')) t.panel.hidden = t !== active
    const b = document.createElement('button')
    b.className =
      'chip' + (t === active ? ' chosen' : '') + (t.prompt ? ' waiting' : t.ws ? ' online' : '')
    const label = (t.admin ? 'sudo · ' : '') + (t.label || identity(t))
    const n = (counts.get(label) || 0) + 1
    counts.set(label, n)
    b.textContent = n === 1 ? label : label + ' · ' + n
    b.title = identity(t)
    b.setAttribute('aria-pressed', String(t === active))
    b.onclick = () => {
      active = t
      syncStatus(t)
      render()
      focus()
      api('select-tab', { id: t.id }).catch(warn)
    }
    list.append(b)
  }
  if (!el('ssh').hidden)
    list.querySelector('.chosen')?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  el('duplicateTab').hidden = !active
  el('duplicateTab').disabled = el('addHost').disabled = tabs.size >= 64
  el('renameTab').hidden = el('closeTab').hidden = !active
  el('connect').hidden = !active
  el('forget').hidden = !active || (!active.synced && !saved(active))
  el('forgetAdmin').hidden = !active?.sudoSaved
  el('admin').disabled = !active
  renderLocation()
  el('toggleIME').disabled = !active?.ws
  el('imeBar').hidden = !active?.ws || !active.ime
  if (imeTarget !== active) {
    el('imeText').value = ''
    imeTarget = active
  }
  el('toggleIME').setAttribute('aria-pressed', String(!!active?.ime))
  el('assist').disabled = !active?.term
  el('softKeys').hidden = !active?.ws
  el('connection').textContent = active ? identity(active) : 'Disconnected'
  el('connect').textContent = active?.ws ? 'Disconnect' : active?.term ? 'Clear' : 'Connect'
  el('pty').classList.toggle('idle', !active?.term)
  if (fromGrid && active) vibe.focus(active)
  if (vibe.visible()) {
    const sudo = [...tabs.values()].find(
      (t) => t.prompt?.kind === 'sudo' && t.prompt.interactive && vibe.number(t),
    )
    if (sudo) ask(sudo, true)
  } else ask(active)
}
function addTab(row) {
  const t = { ...row, panel: document.createElement('div') }
  t.panel.className = 'terminalPanel'
  tabs.set(t.id, t)
  return t
}
function connect(t, resume = false, background = false) {
  if (t.term) disconnect(t)
  t.ready = false
  if (!resume && !background) active = t
  el('pty').append(t.panel)
  t.panel.hidden = t !== active
  t.term = new Terminal({
    allowProposedApi: true,
    fontFamily: window.sshFont,
    fontSize: window.sshSize,
    cursorBlink: true,
    scrollback: 10000,
    theme: palette(),
  })
  t.term.loadAddon(new UnicodeGraphemesAddon())
  t.fit = new FitAddon()
  t.term.loadAddon(t.fit)
  t.term.open(t.panel)
  const terminal = t.term
  bindIME(terminal)
  let live = !resume
  terminal.parser.registerOscHandler(7, (uri) => {
    if (!uri.startsWith('file://')) return false
    try {
      if (live) rememberFolder(t, decodeURIComponent(new URL(uri).pathname))
    } catch {}
    return true
  })
  terminal.parser.registerOscHandler(1337, (value) => {
    if (!value.startsWith('CurrentDir=')) return false
    if (live) rememberFolder(t, value.slice(11))
    return true
  })
  const ws = (t.ws = new WebSocket(new URL('ssh', location.href).href.replace(/^http/, 'ws')))
  ws.binaryType = 'arraybuffer'
  render()
  focus()
  t.term.onScroll(() => {
    const term = t.term
    if (term && term.buffer.normal.baseY > term.options.scrollback - 2048) {
      term.options.scrollback = Math.min(4294960000, term.options.scrollback * 2)
    }
  })
  t.term.onData((text) => send(t, text))
  t.term.onResize((size) => {
    if (ws.readyState === 1) ws.send(JSON.stringify(size))
  })
  ws.onopen = () => {
    if (ws !== t.ws) return
    ws.send(JSON.stringify({ id: t.id, resume, cols: t.term.cols, rows: t.term.rows }))
  }
  ws.onmessage = async (e) => {
    if (ws !== t.ws) return
    if (typeof e.data === 'string') {
      const request = JSON.parse(e.data)
      if (request.kind === 'clear') {
        vibe.forgetOutput(t)
        terminal.write('', () => terminal.reset())
        return
      }
      if (request.kind === 'archiveError') {
        warn(Error('Could not save terminal history. Check available disk space.'))
        return
      }
      if (request.kind === 'vibeHome') {
        if (t.folderRequest?.request === request.request) t.folderRequest.finish(request.ok)
        return
      }
      if (request.kind === 'ready') {
        t.ready = true
        return
      }
      if (request.kind === 'live') {
        t.ready = request.ready || t.admin
        // Apply the boundary in xterm's write queue so replay cannot overwrite a saved path.
        terminal.write('', () => {
          live = true
          if (t.term === terminal) terminal.scrollToBottom()
        })
        return
      }
      if (request.kind === 'answered') {
        if (promptTab === t) dismiss()
        t.request = t.prompt = null
        render()
        return
      }
      t.request = request.id
      if (['sudo', 'password'].includes(request.kind))
        request.record = await readEntry(t, request.kind).catch(() => null)
      if (request.kind === 'sudo' && !request.record?.entry)
        request.login = await readEntry(t).catch(() => null)
      if (ws === t.ws && t.request === request.id) {
        t.prompt = request
        render()
      }
    } else {
      const term = t.term
      if (live) vibe.pulse(t, false)
      term.write(new Uint8Array(e.data))
    }
  }
  ws.onclose = () => {
    if (ws !== t.ws) return
    if (promptTab === t) dismiss()
    t.prompt = t.ws = null
    t.term.options.disableStdin = true
    render()
    retry(t)
  }
}
function favorites(rows) {
  const list = el('favorites')
  list.replaceChildren()
  for (const record of rows) {
    const group = document.createElement('span')
    const b = document.createElement('button')
    b.textContent = '★ ' + (record.label || identity(record))
    b.title = identity(record)
    b.onclick = () => start(record).catch(warn)
    const remove = document.createElement('button')
    remove.textContent = '×'
    remove.setAttribute('aria-label', 'Remove favorite ' + identity(record))
    remove.onclick = async () => {
      try {
        favorites((await api('unfavorite', { id: record.id })).rows)
      } catch (e) {
        warn(e)
      }
    }
    group.append(b, remove)
    list.append(group)
  }
}
async function start(dest) {
  const { host, user, port, label } = dest
  const { rows } = await api('open-tab', { host, user, port, label })
  el('hostSheet').close()
  if (vibe.visible()) {
    vibe.hide()
    fromGrid = true
    expand(true)
  }
  const t = addTab(rows[0])
  syncStatus(t)
  connect(t)
}
window.closeSSH = () => {
  fromGrid = false
  vibe.reset()
  expand(false)
  for (const t of tabs.values()) disconnect(t)
  tabs.clear()
  active = wallet = null
  dismiss()
  render()
  favorites([])
}
window.openSSH = async (address) => {
  const initial = wallet !== address
  if (wallet !== address) {
    window.closeSSH()
    wallet = address
  }
  const [hosts, state] = await Promise.all([api('favorites'), api('tabs')])
  if (wallet !== address) return
  favorites(hosts.rows)
  for (const row of state.rows)
    if (!tabs.has(row.id)) addTab(row)
    else Object.assign(tabs.get(row.id), row)
  for (const [id, t] of tabs) if (!t.term && !state.rows.some((r) => r.id === id)) tabs.delete(id)
  if (!tabs.has(active?.id)) active = tabs.values().next().value
  if (initial) vibe.restore(state.layout)
  const chosen = active
  for (const row of state.rows) {
    const t = tabs.get(row.id)
    if (row.live && !t.ws) {
      connect(t, true)
    }
  }
  active = chosen
  if (active) syncStatus(active)
  el('vaultStatus').parentElement.hidden = address === 'desktop'
  el('vaultStatus').textContent = root ? 'Vault unlocked' : 'Sign in again to unlock the vault.'
  el('unlockVault').hidden = !!root
  render()
  focus()
  return state.page === 'vibeShell' ? 'vibeShell' : active && state.restore ? 'shell' : false
}
window.showSSH = () => {
  render()
  focus()
}
window.addEventListener('pagehide', window.closeSSH)
new ResizeObserver(() => {
  if (!vibe.visible() && active?.fit) fitVisible(active.panel, active.fit)
}).observe(el('pty'))
el('connect').onclick = () => {
  if (!active) return
  if (active.term) {
    api('disconnect', { id: active.id }).catch(warn)
    disconnect(active)
    render()
  } else connect(active)
}
el('vibeCloseAll').onclick = async () => {
  const sessions = [...tabs.values()]
  const n = sessions.length
  if (
    !n ||
    !confirm(
      document.documentElement.lang === 'ko'
        ? '숨겨진 세션을 포함해 SSH 세션 ' +
            n +
            '개를 모두 닫을까요? 진행 중인 작업이 중단될 수 있습니다.'
        : 'Close all ' +
            n +
            ' SSH sessions, including hidden ones? Running tasks may be interrupted.',
    )
  )
    return
  el('vibeCloseAll').disabled = true
  try {
    if (!el('vibeStop').hidden) await api('vibe-stop')
    for (const t of sessions) {
      if (tabs.get(t.id) !== t) continue
      await api('close-tab', { id: t.id })
      if (tabs.get(t.id) !== t) continue
      disconnect(t)
      tabs.delete(t.id)
    }
  } catch (e) {
    warn(e)
  } finally {
    if (!tabs.has(active?.id)) active = tabs.values().next().value
    render()
    vibe.refresh()
    el('vibeCloseAll').disabled = !tabs.size
  }
}
async function closeNode(t) {
  await api('close-tab', { id: t.id })
  if (tabs.get(t.id) !== t) return
  disconnect(t)
  tabs.delete(t.id)
  if (active === t) active = tabs.values().next().value
  render()
  el('vibeCloseAll').disabled = !tabs.size
}
el('closeTab').onclick = async () => {
  if (!active) return
  try {
    await closeNode(active)
    focus()
  } catch (e) {
    warn(e)
  }
}
el('unlockVault').onclick = () => locked().catch(warn)
el('addHost').onclick = () => {
  el('hostSheet').querySelector('p').textContent =
    'Favorites sync to your wallet. Saving passwords is optional.'
  el('hostSheet').showModal()
  window.slideIn(el('hostSheet'))
  el('host').focus()
}
el('cancelHost').onclick = () => el('hostSheet').close()
el('openHost').onclick = async () => {
  let host = el('host').value.trim()
  if (/[^\x00-\x7F]/.test(host) && !/[\s/@?#:]/.test(host))
    host = new URL('https://' + host).hostname
  const user = el('sshUser').value.trim(),
    port = Number(el('port').value)
  const label = el('hostLabel').value.trim()
  const dest = { host, user, port, label }
  el('openHost').disabled = true
  try {
    if (el('starHost').checked) favorites((await api('favorite', dest)).rows)
    await start(dest)
    el('starHost').checked = false
    el('hostLabel').value = ''
    window.celebrate(el('addHost'))
  } catch (e) {
    el('hostSheet').querySelector('p').textContent = e.message
  } finally {
    el('openHost').disabled = false
  }
}
for (const b of el('softKeys').children)
  b.onclick = () => {
    if (active?.term) {
      send(active, String.fromCharCode(Number(b.dataset.key)))
      focus()
    }
  }

el('admin').onclick = async () => {
  const t = active
  if (!t || !confirm('Open a new administrator shell (sudo -i) on ' + identity(t) + '?')) return
  try {
    const { rows } = await api('open-tab', {
      host: t.host,
      user: t.user,
      port: t.port,
      label: t.label,
      admin: true,
    })
    const elevated = addTab(rows[0])
    syncStatus(elevated)
    connect(elevated)
  } catch (e) {
    warn(e)
  }
}
function expand(enabled) {
  const ssh = el('ssh')
  if (!enabled && document.fullscreenElement === ssh) document.exitFullscreen().catch(() => {})
  ssh.classList.toggle('expanded', enabled)
  if (!enabled && fromGrid) {
    fromGrid = false
    vibe.back(active)
  }
  el('exitSSH').lastElementChild.textContent = fromGrid ? 'Grid' : 'Exit full screen'
  el('exitSSH').hidden = !enabled
  el('expand').hidden = enabled
  el('expand').setAttribute('aria-pressed', String(enabled))
  requestAnimationFrame(focus)
}
document.addEventListener('fullscreenchange', () => {
  if (!document.fullscreenElement) expand(false)
})
el('exitSSH').onclick = () => expand(false)
el('expand').onclick = () => {
  const ssh = el('ssh')
  const enabled = !ssh.classList.contains('expanded')
  expand(enabled)
  if (enabled) ssh.requestFullscreen?.().catch(() => {})
}
document.addEventListener(
  'keydown',
  (e) => {
    if (
      !e.isComposing &&
      e.keyCode !== 229 &&
      e.key === 'Escape' &&
      el('ssh').classList.contains('expanded') &&
      !document.querySelector('dialog[open]')
    ) {
      e.preventDefault()
      e.stopPropagation()
      expand(false)
    }
  },
  true,
)
el('jumpEnd').onclick = () => {
  active?.term?.scrollToBottom()
  focus()
}
el('assist').onclick = () => {
  const term = active?.term
  if (!term) return
  el('excerpt').value = term.getSelection().slice(0, 8000)
  el('assistModel').textContent = el('modelQuick').textContent
  el('assistSheet').showModal()
  window.slideIn(el('assistSheet'))
  el('question').focus()
}
el('includeScreen').onclick = () => {
  const b = active.term.buffer.active
  const lines = []
  for (let i = b.viewportY; i < b.viewportY + active.term.rows; i++)
    lines.push(b.getLine(i)?.translateToString(true) || '')
  el('excerpt').value = lines.join('\n').trim().slice(-8000)
}
el('askAssist').onclick = async () => {
  const button = el('askAssist')
  button.disabled = true
  el('advice').textContent = 'Working…'
  try {
    const data = await api('ssh-assist', {
      question: el('question').value,
      selection: el('excerpt').value,
    })
    el('advice').textContent = [data.answer, data.usage].filter(Boolean).join('\n\n')
  } catch (e) {
    el('advice').textContent = e.message
  } finally {
    button.disabled = false
  }
}
el('closeAssist').onclick = () => el('assistSheet').close()
el('assistSheet').onclose = () => {
  for (const id of ['excerpt', 'question']) el(id).value = ''
  el('advice').textContent = ''
  focus()
}

function palette() {
  return document.documentElement.dataset.theme === 'light'
    ? {
        background: '#f8fafc',
        foreground: '#162738',
        cursor: '#006b61',
        selectionBackground: '#96d5e2',
        black: '#1b2430',
        brightBlack: '#586477',
        red: '#ad2939',
        green: '#007345',
        yellow: '#855405',
        blue: '#174ba7',
        magenta: '#7f3186',
        cyan: '#00677c',
        white: '#657381',
        brightWhite: '#425368',
        brightGreen: '#07744a',
        brightYellow: '#8d5b00',
        brightCyan: '#08738d',
      }
    : { background: '#090e14', foreground: '#dee7ef', cursor: '#97f6cf' }
}
window.restyleSSH = () => {
  for (const t of tabs.values())
    if (t.term) {
      t.term.options.theme = palette()
      t.term.options.fontFamily = window.sshFont
      if (t.panel.parentElement === el('pty')) t.term.options.fontSize = window.sshSize
      else fitVisible(t.panel, t.fit)
      t.term.refresh(0, t.term.rows - 1)
    }
  requestAnimationFrame(focus)
}
let editing
el('renameTab').onclick = () => {
  if (!active) return
  editing = active
  el('tabLabel').value = active.label || identity(active)
  el('renameHost').showModal()
  el('tabLabel').select()
}
el('cancelName').onclick = () => el('renameHost').close()
el('hostNameForm').onsubmit = async (e) => {
  e.preventDefault()
  const t = editing,
    label = el('tabLabel').value.trim()
  if (!label) return
  try {
    await api('rename-tab', { id: t.id, label })
    t.label = label
    el('renameHost').close()
    render()
  } catch (e) {
    warn(e)
  }
}

function retry(t, delay = 1200) {
  clearTimeout(t.retry)
  t.retry = setTimeout(async () => {
    if (!wallet || tabs.get(t.id) !== t || t.ws || !t.term) return
    try {
      const { rows } = await api('tabs')
      if (t.ws || !t.term || tabs.get(t.id) !== t) return
      if (rows.some((row) => row.id === t.id && row.live)) connect(t, true)
      else t.term.writeln('\r\n[Session ended]')
    } catch {
      if (wallet) retry(t, Math.min(15000, delay * 2))
    }
  }, delay)
}
function wake() {
  if (document.hidden) return
  for (const t of tabs.values()) if (t.term && !t.ws) retry(t, 50)
}
window.addEventListener('online', wake)
document.addEventListener('visibilitychange', wake)
window.addEventListener('pageshow', (e) => {
  if (e.persisted) location.reload()
})

let imeTarget, remoteTarget
el('toggleIME').onclick = () => {
  if (!active) return
  active.ime = !active.ime
  render()
  if (active.ime) el('imeText').focus()
  else focus()
}
function insert(enter) {
  const field = el('imeText')
  if (imeTarget !== active || !active?.ws || active.prompt) return
  send(active, field.value + (enter ? '\r' : ''))
  field.value = ''
  field.focus()
}
el('imeInsert').onclick = () => insert(false)
el('imeEnter').onclick = () => insert(true)
el('imeText').onkeydown = (e) => {
  if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) {
    e.preventDefault()
    insert(true)
  }
}

function renderLocation() {
  el('sshLocation').hidden = !active
  el('remotePath').textContent = active?.cwd || 'Remote folder'
  el('remotePath').title = active?.cwd || ''
  el('readPath').disabled = !active?.ws || !!active.prompt
  el('returnPath').hidden = !active?.cwd
  el('returnPath').disabled = el('readPath').disabled
}
async function saveFolder(t, cwd) {
  if (tabs.get(t.id) !== t || cwd === t.cwd) return
  await api('tab-folder', { id: t.id, cwd })
  t.cwd = cwd
  if (t === active) renderLocation()
}
function rememberFolder(t, path) {
  if (!path.startsWith('/') || path.length > 4096 || /[\u0000-\u001f\u007f]/.test(path)) return
  clearTimeout(t.folderTimer)
  t.cwd = path
  if (active === t) renderLocation()
}
el('readPath').onclick = () => {
  if (!active?.ws) return
  send(active, 'printf \'\\033]1337;CurrentDir=%s\\007\' "$PWD"\r')
  focus()
}
el('remotePath').onclick = () => {
  if (!active) return
  remoteTarget = active
  el('remoteFolder').setCustomValidity('')
  el('remoteFolder').value = active.cwd || '/'
  el('remoteSheet').showModal()
  el('remoteFolder').focus()
}
el('cancelRemote').onclick = () => el('remoteSheet').close()
el('remoteForm').onsubmit = async (e) => {
  e.preventDefault()
  clearTimeout(remoteTarget.folderTimer)
  try {
    await saveFolder(remoteTarget, el('remoteFolder').value)
    el('remoteSheet').close()
  } catch (e) {
    el('remoteFolder').setCustomValidity(e.message)
    el('remoteFolder').reportValidity()
  }
}
el('remoteFolder').oninput = () => el('remoteFolder').setCustomValidity('')
el('returnPath').onclick = () => {
  if (!active?.ws || !active.cwd?.startsWith('/') || /[\u0000-\u001f\u007f]/.test(active.cwd))
    return
  send(active, "cd -- '" + active.cwd.replaceAll("'", "'\\''") + "'\r")
  focus()
}
