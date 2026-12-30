import {
  coffeeResult,
  taskKeys,
  typingBurst,
  installTypingPreview,
  showCode,
  stopCode,
  showSteps,
} from './live-code.js'
import { dissolveHistory } from './dust.js'
import { typography } from './fonts.js'
import { animate, stagger } from 'motion'
import { translate } from './words.js'

const get = (id) => document.getElementById(id)
const reduce = matchMedia('(prefers-reduced-motion: reduce)')
const root = document.documentElement
const defaults = {
  language: 'en',
  theme: 'dark',
  layout: innerWidth <= 700 ? 'vertical' : 'horizontal',
}
let prefs = { ...defaults },
  local = false,
  loaded = false
try {
  const raw = localStorage.getItem('supercode.ui')
  if (raw) {
    Object.assign(prefs, JSON.parse(raw))
    local = true
  }
} catch {}
const type = typography(get, (values) => {
  Object.assign(prefs, values)
  changed()
})
function apply() {
  document.querySelector('meta[name="theme-color"]').content =
    prefs.theme === 'light' ? '#f4f8fa' : '#0c1015'
  root.lang = prefs.language
  root.dataset.theme = prefs.theme
  type(prefs)
  root.dataset.layout = prefs.layout
  get('language').value = prefs.language
  get('theme').textContent = prefs.theme === 'dark' ? '☼' : '☾'
  get('layout').textContent = prefs.layout === 'vertical' ? '⬒' : '◫'
  translate(document.body, prefs.language)
}
apply()
let saves = Promise.resolve()
function changed() {
  local = true
  apply()
  const values = { ...prefs }
  try {
    localStorage.setItem('supercode.ui', JSON.stringify(values))
  } catch {}
  if (!get('desk').hidden) saves = saves.then(() => api('preferences', values)).catch(warn)
}
get('theme').onclick = () => {
  prefs.theme = prefs.theme === 'dark' ? 'light' : 'dark'
  changed()
}
get('layout').onclick = () => {
  prefs.layout = prefs.layout === 'vertical' ? 'horizontal' : 'vertical'
  changed()
}
get('language').onchange = (e) => {
  prefs.language = e.target.value
  changed()
}
new MutationObserver((changes) => {
  for (const change of changes) {
    if (
      change.target.closest?.(
        '#favorites,#sessions,#connections,#sshIdentity,#connection,#pty,#log pre,#detailBody,#list,#phrase,.recordText,.session strong,#advice,#folders,#cwdButton,#models,#modelQuick,#project,#path',
      )
    )
      continue
    if (change.type === 'attributes' || [...change.addedNodes].some((n) => n.nodeType === 3))
      translate(change.target, prefs.language)
    else for (const n of change.addedNodes) if (n.nodeType === 1) translate(n, prefs.language)
  }
}).observe(document.body, {
  childList: true,
  subtree: true,
  attributes: true,
  attributeFilter: ['placeholder'],
})

let current, db
function openDB() {
  return (db ??= new Promise((resolve, reject) => {
    const req = indexedDB.open('supercode', 1)
    req.onupgradeneeded = () => req.result.createObjectStore('drafts')
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  }))
}
async function draft(key, operation) {
  const database = await openDB()
  return new Promise((resolve, reject) => {
    const tx = database.transaction('drafts', 'readwrite')
    const req = operation(tx.objectStore('drafts'), key)
    tx.oncomplete = () => resolve(req.result)
    tx.onabort = () => reject(tx.error)
  })
}
window.saveDraft = () => {
  if (!current) return
  const value = { text: get('input').value, images: [...attachments] }
  return draft(current, (store, k) =>
    value.text || value.images.length ? store.put(value, k) : store.delete(k),
  ).catch(() => warn(Error('Draft storage unavailable.')))
}
window.clearDraft = async () => {
  const key = current
  current = null
  if (key)
    await openDB()
      .then((database) => database.transaction('drafts', 'readwrite').objectStore('drafts').clear())
      .catch(() => {})
}
get('input').addEventListener('input', window.saveDraft)
window.workspace = async (cwd, provider, wallet, session) => {
  if (!loaded) {
    loaded = true
    if (local) changed()
    else {
      const { ui } = await api('appearance')
      if (ui && !local) {
        prefs = ui
        apply()
        try {
          localStorage.setItem('supercode.ui', JSON.stringify(ui))
        } catch {}
      }
    }
  }
  const key = JSON.stringify([wallet, provider, session])
  if (current === key) return
  current = key
  const saved = await draft(key, (store, k) => store.get(k)).catch(() => null)
  if (current !== key) return
  get('input').value = saved?.text || ''
  attachments = saved?.images || []
  thumbnails()
}
window.welcomePanel = () => {
  const el = document.createElement('section')
  el.id = 'introPanel'
  el.innerHTML =
    '<div class="skyline"><div class="eyebrow">SUPERCODE</div><h1>Ready to code</h1><img class="bot" src="/bot.png" alt=""></div><div class="quick"></div>'
  for (const cmd of ['/status', '/plan ', '/review', '/library ']) {
    const button = document.createElement('button')
    button.textContent = cmd + ' ↗'
    button.onclick = () => {
      get('input').value = cmd
      get('input').focus()
      window.saveDraft()
    }
    el.lastChild.append(button)
  }
  get('log').append(el)
}

const paths = [
  'M4 5l7 7-7 7m9 0h7',
  'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7zM10 6h4M6 10v4M18 10v4M10 18h4',
  'M3 3h7v9H3zM14 3h7v5h-7zM3 16h7v5H3zM14 12h7v9h-7z',
  'M4 4v16m5-16v16m5-15 6 15',
  'M5 3h14v13l-5 5H5zM9 8h6m-6 4h5m0 9v-5h5',
  'M9 4H3v6m12-6h6v6M3 14v6h6m6 0h6v-6M8 9l3 3-3 3m5 0h3',
  'M4 7h3m5 0h8M4 17h9m5 0h2M7 5h5v4H7zm6 10h5v4h-5z',
]
paths.push('M3 4h18v16H3zM3 17l6-6 4 4 3-3 5 5M15 8h2', 'M4 4h16v16H4zM8 8h8M8 12h8M8 16h4')
const nav = document.querySelector('nav')
for (const [i, button] of [...nav.children].entries()) {
  const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  icon.setAttribute('viewBox', '0 0 24 24')
  icon.setAttribute('aria-hidden', 'true')
  const path = document.createElementNS(icon.namespaceURI, 'path')
  path.setAttribute('d', paths[i])
  icon.append(path)
  button.prepend(icon)
}
window.transitionPage = (page, button) => {
  page.scrollTop = 0
  const old = nav.querySelector('[aria-current]')
  old?.removeAttribute('aria-current')
  button.setAttribute('aria-current', 'page')
  button.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  if (reduce.matches) return
  if (old) {
    const a = old.getBoundingClientRect(),
      b = button.getBoundingClientRect()
    const ghost = document.createElement('div')
    ghost.className = 'glide'
    document.body.append(ghost)
    Object.assign(ghost.style, {
      left: a.x + 'px',
      top: a.y + 'px',
      width: a.width + 'px',
      height: a.height + 'px',
    })
    animate(
      ghost,
      { x: b.x - a.x, y: b.y - a.y, width: b.width },
      { type: 'spring', stiffness: 420, damping: 34 },
    )
    animate(ghost, { opacity: [0, 0.85, 0] }, { duration: 0.38 }).then(() => ghost.remove())
  }
  animate(page, { opacity: [0, 1], y: [8, 0] }, { duration: 0.24, ease: 'easeOut' })
}
get('chat').setAttribute('aria-current', 'page')
window.revealMetrics = () => {
  showFlux()
  if (!reduce.matches)
    animate(
      '#dashboard .aiUsage .panel, #taskUsage, #dashboard .metric',
      { opacity: [0, 1], y: [10, 0] },
      { delay: stagger(0.035), duration: 0.26 },
    )
}
document.addEventListener('pointerdown', (e) => {
  const b = e.target.closest('button')
  if (b && !reduce.matches) animate(b, { scale: [1, 0.955, 1] }, { duration: 0.25 })
})
let effects
function loadEffects() {
  effects ??= new Promise((resolve) => {
    const script = document.createElement('script')
    script.onload = () => resolve(window.burst)
    script.onerror = () => resolve(null)
    script.src = '/sparks.js'
    document.head.append(script)
  })
  return effects
}
window.taskKeys = taskKeys
window.typingBurst = typingBurst
window.coffeeResult = coffeeResult
window.showSteps = showSteps
window.showCode = showCode
installTypingPreview(get('modelQuick'))
window.stopCode = stopCode
window.prepareDust = () => {
  if (!reduce.matches && !navigator.connection?.saveData) return loadEffects()
}
window.dissolveHistory = (log) => dissolveHistory(log, reduce)
async function showFlux() {
  const banner = get('dashboard').querySelector('.skyline')
  if (reduce.matches || navigator.connection?.saveData) return
  await loadEffects()
  if (!reduce.matches && banner.offsetWidth) window.fluxScene?.(get('flux'), reduce)
}
window.celebrate = async (target) => {
  if (reduce.matches || !target.offsetWidth) return
  const play = await loadEffects()
  play?.(target.getBoundingClientRect())
}
document.addEventListener('click', (e) => {
  if (e.target.matches('.bot')) window.celebrate(e.target)
})

window.slideIn = (node) => {
  if (!reduce.matches)
    animate(
      node,
      { opacity: [0, 1], y: [12, 0], scale: [0.98, 1] },
      { type: 'spring', stiffness: 385, damping: 30 },
    )
}
document.addEventListener('click', (event) => {
  const b = event.target.closest('.rail button')
  if (b) window.slideIn(b)
})
