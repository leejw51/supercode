import { caretTrail } from './caret-trail.js'
import { animate } from 'motion'

const reduce = matchMedia('(prefers-reduced-motion: reduce)')
let live
function node(tag, cls, text) {
  const el = document.createElement(tag)
  el.className = cls
  if (text) el.textContent = text
  return el
}

// Only text nodes, even for HTML snippets. Highlight at most the current line.
function paint(line, text) {
  line.replaceChildren()
  const tokens =
    /((?:\/\/|# ).*$|"(?:[^"\\]|\\.)*"|'[^']*'|\b(?:fn|pub|use|mod|let|mut|const|var|function|def|class|struct|enum|impl|import|from|return|for|while|in|if|else|match|true|false|async|await|int|void|package|type|export)\b|\b\d+\b)/g
  for (const [index, piece] of text.split(tokens).entries()) {
    if (!piece) continue
    const type = /^(\/\/|# )/.test(piece)
      ? 'comment'
      : /^["']/.test(piece)
        ? 'string'
        : /^\d/.test(piece)
          ? 'number'
          : 'keyword'
    line.append(index % 2 ? node('span', type, piece) : document.createTextNode(piece))
  }
}
export function stopCode() {
  if (!live) return
  const old = live
  live = null
  cancelAnimationFrame(old.frame)
  old.fx?.stop()
  old.panel.remove()
}

function create(log) {
  const panel = node('article', 'liveCode'),
    head = node('div', 'liveHead'),
    file = node('strong', ''),
    indicator = node('span', 'liveIndicator', 'LIVE DRAFT'),
    body = node('div', 'liveBody'),
    caret = node('i', 'liveCaret')
  head.append(node('span', 'liveIcon', '</>'), file, indicator)
  const korean = document.getElementById('language').value === 'ko'
  const pause = node('button', 'followCode', korean ? '화면 멈춤' : 'Pause view')
  pause.type = 'button'
  pause.onclick = () => {
    state.paused = !state.paused
    pause.textContent = state.paused
      ? korean
        ? '이어서 보기'
        : 'Follow live'
      : korean
        ? '화면 멈춤'
        : 'Pause view'
    indicator.textContent = state.paused ? 'PAUSED' : 'LIVE DRAFT'
    if (!state.paused) {
      state.body.scrollTop = state.body.scrollHeight
      if (state.shown !== state.target) state.target = state.shown
      showCode(log, state.latest)
    }
  }
  head.append(pause)
  const viewport = node('div', 'liveViewport')
  viewport.append(body)
  panel.append(head, viewport)
  panel.setAttribute('aria-label', 'Code preview')
  caret.setAttribute('aria-hidden', 'true')
  log.append(panel)
  if (!reduce.matches)
    animate(panel, { opacity: [0, 1], y: [10, 0] }, { duration: 0.32, ease: [0.16, 1, 0.3, 1] })
  const state = {
    panel,
    file,
    body,
    caret,
    indicator,
    shown: '',
    target: '',
    line: 0,
    last: 0,
    credit: 0,
  }
  try {
    if (!reduce.matches) state.fx = caretTrail(body, caret, reduce)
  } catch {
    /* The CSS caret works without WebGL. */
  }
  return state
}

export function showCode(log, source) {
  if (!source?.code || !log.offsetWidth) return
  const bottom = log.scrollHeight - log.clientHeight - log.scrollTop < 60
  if (live && !live.panel.isConnected) stopCode()
  const s = (live ??= create(log))
  s.latest = source
  if (s.paused) return
  if (s.file.textContent === source.file && s.target === source.code && s.first === source.line)
    return
  if (
    s.file.textContent !== source.file ||
    !source.code.startsWith(s.target) ||
    s.first !== source.line
  ) {
    s.file.textContent = source.file
    s.fx?.reset()
    s.body.replaceChildren()
    s.first = source.line
    s.shown = ''
  }
  s.target = source.code
  if (bottom) log.scrollTop = log.scrollHeight
  if (s.frame) return
  function step(now) {
    s.frame = 0
    if (live !== s || !s.panel.isConnected || s.paused) return
    const follow = s.body.scrollHeight - s.body.scrollTop - s.body.clientHeight < 36
    const pinned = log.scrollHeight - log.scrollTop - log.clientHeight < 60
    const left = s.target.length - s.shown.length
    const dt = Math.min(60, now - s.last)
    s.last = now
    s.credit += dt * (0.066 + left * 0.0027) * (0.65 + Math.random() * 0.7)
    let count = reduce.matches ? left : Math.min(left, Math.floor(s.credit))
    if (count) {
      s.credit = 0
      let end = s.shown.length + count
      if (/[\uD800-\uDBFF]/.test(s.target[end - 1])) end++
      const chunk = s.target.slice(s.shown.length, end)
      const lines = chunk.split('\n')
      if (!s.shown) {
        s.line = s.first
        s.partial = ''
      }
      for (let i = 0; i < lines.length; i++) {
        if (i || !s.shown) {
          if (i) {
            s.line++
            s.partial = ''
          }
          const row = node('div', 'liveLine')
          s.text = node('code', '')
          row.append(node('span', 'gutter', String(s.line)), s.text)
          s.body.append(row)
          if (s.body.childElementCount > 180) s.body.firstElementChild.remove()
        }
        s.partial += lines[i]
        paint(s.text, s.partial)
      }
      s.text.append(s.caret)
      s.shown = s.target.slice(0, end)
      if (follow) s.body.scrollTop = s.body.scrollHeight
      if (pinned) log.scrollTop = log.scrollHeight
      s.fx?.pulse()
    }
    if (s.shown !== s.target) s.frame = requestAnimationFrame(step)
  }
  s.frame = requestAnimationFrame(step)
}

const actions = {
  search: ['Search', '탐색', 'M16 10a6 6 0 1 1-12 0 6 6 0 1 1 12 0M14 14l6 6'],
  read: ['Read', '읽기', 'M5 3h9l5 5v13H5zM14 3v6h5M9 13h6M9 17h4'],
  edit: ['Edit', '수정', 'M4 16L16 4l4 4L8 20H4zM13 7l4 4'],
  debug: ['Debug', '디버깅', 'M5 8l7 5 7-5M12 13v8M4 13v4l8 4 8-4v-4M4 8l8-5 8 5'],
  test: ['Test', '테스트', 'M9 3h6M10 3v7L4 20h16l-6-10V3M8 14h8'],
  run: ['Run', '실행', 'M6 4l13 8-13 8z'],
}
function icon(path) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  const line = document.createElementNS(svg.namespaceURI, 'path')
  line.setAttribute('d', path)
  svg.setAttribute('viewBox', '0 0 24 24')
  svg.setAttribute('aria-hidden', 'true')
  svg.append(line)
  return svg
}
export function showSteps(log, timeline, complete = false) {
  const steps = timeline?.steps
  if (!steps?.length || !log.offsetWidth) return
  const korean = document.getElementById('language').value === 'ko'
  let feed = log.querySelector('.workFeed.live')
  const bottom = log.scrollHeight - log.scrollTop - log.clientHeight < 60
  if (!feed) {
    feed = node('article', 'workFeed live')
    const title = node('div', 'workTitle')
    title.append(node('span', '', korean ? '작업 흐름' : 'Activity'), node('span', 'workCount'))
    feed.append(title, node('div', 'workList'))
    const anchor =
      log.querySelector('.liveCode') ||
      (complete && log.lastElementChild?.matches('.agent') ? log.lastElementChild : null)
    log.insertBefore(feed, anchor)
  }
  const list = feed.querySelector('.workList')
  const visible = complete ? steps : steps.slice(-5)
  const ids = new Set(visible.map((s) => String(s.id)))
  for (const child of [...list.children]) if (!ids.has(child.dataset.step)) child.remove()
  const count = String(steps.at(-1).id).padStart(2, '0')
  feed.querySelector('.workCount').textContent = count + (korean ? ' 단계' : ' STEPS')
  for (const step of visible) {
    const state = step.state || (complete ? 'stopped' : 'active')
    let row = list.querySelector('[data-step="' + Number(step.id) + '"]')
    if (row?.dataset.state === state) continue
    const fresh = !row
    if (!row) {
      row = node('div', 'workStep')
      row.dataset.step = step.id
      const action = actions[step.kind] || actions.search
      const badge = node('span', 'workBadge')
      badge.append(icon(action[2]))
      const files = node('div', 'workFiles')
      for (const file of step.files) files.append(node('code', '', file))
      if (!step.files.length) files.append(node('span', '', korean ? '작업 폴더' : 'Workspace'))
      row.append(
        badge,
        node('strong', '', action[korean ? 1 : 0]),
        files,
        node('span', 'workState'),
      )
      row.dataset.kind = step.kind
      list.append(row)
    }
    row.dataset.state = state
    row.lastElementChild.textContent = {
      done: '✓',
      failed: korean ? '실패' : 'Failed',
      active: '•••',
      stopped: '–',
    }[state]
    if (!reduce.matches && !complete)
      animate(
        fresh ? row : row.lastElementChild,
        { opacity: [0, 1], x: [-8, 0] },
        { duration: 0.32, ease: [0.16, 1, 0.3, 1] },
      )
  }
  if (complete) {
    feed.classList.remove('live')
    const details = node('details', 'workSummary')
    const summary = node(
      'summary',
      '',
      korean ? '작업 흐름 · ' + count + ' 단계' : 'Activity · ' + count + ' steps',
    )
    details.append(summary, list)
    feed.replaceChildren(details)
  }
  fileEvents(feed, steps, korean, complete)
  if (timeline.patches?.length) showChanges(feed, timeline.patches, korean)
  for (const file of feed.querySelectorAll('.workFiles code,.fileCaption code')) {
    const target = [...feed.querySelectorAll('.fileEdit')]
      .reverse()
      .find((el) => el.querySelector('strong').textContent === file.textContent)
    if (!target) continue
    file.tabIndex = 0
    file.setAttribute('role', 'button')
    file.title = korean ? '변경 내용 보기' : 'View changes'
    file.onclick = () => {
      target.open = true
      target.scrollIntoView({ behavior: reduce.matches ? 'instant' : 'smooth', block: 'nearest' })
      target.querySelector('summary').focus({ preventScroll: true })
    }
    file.onkeydown = (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault()
        file.click()
      }
    }
  }
  if (bottom && !live?.paused) log.scrollTop = log.scrollHeight
}

// Replay only the latest changed lines. The result and execution are already complete.
function typeEdit(details, body) {
  if (reduce.matches || document.hidden || !details.open) return
  const rows = [...body.querySelectorAll('.insert code')].filter((el) => el.textContent.length)
  if (!rows.length) return
  const original = rows.map((el) => el.textContent)
  const total = original.reduce((n, line) => n + line.length, 0)
  const rate = Math.max(0.136, total / 4100)
  const caret = node('i', 'liveCaret patchCaret')
  caret.setAttribute('aria-hidden', 'true')
  let fx,
    frame,
    i = 0,
    pos = 0,
    credit = 0,
    previous = performance.now()
  try {
    fx = caretTrail(body, caret, reduce)
  } catch {
    /* CSS caret only */
  }
  const handlers = new AbortController()
  function finish() {
    handlers.abort()
    cancelAnimationFrame(frame)
    caret.remove()
    fx?.stop()
    for (let j = i; j < rows.length; j++) rows[j].textContent = original[j]
    for (const row of rows) row.style.removeProperty('min-height')
    details.classList.remove('typingPatch')
  }
  for (const event of ['pointerdown', 'keydown', 'wheel', 'touchstart'])
    details.addEventListener(event, finish, { signal: handlers.signal, passive: true })
  details.classList.add('typingPatch')
  const heights = rows.map((row) => row.offsetHeight)
  rows.forEach((row, j) => {
    row.style.minHeight = heights[j] + 'px'
    row.replaceChildren()
  })
  const start = previous
  function step(now) {
    if (
      !details.isConnected ||
      !details.open ||
      reduce.matches ||
      document.hidden ||
      now - start > 5400
    )
      return finish()
    credit += Math.min(50, now - previous) * rate * (0.75 + Math.random() * 0.5)
    previous = now
    while (i < rows.length && credit >= 1) {
      const text = original[i]
      let end = Math.min(text.length, pos + Math.floor(credit))
      if (end < text.length && /[\uDC00-\uDFFF]/.test(text[end])) end++
      credit -= end - pos
      pos = end
      const row = rows[i]
      row.textContent = text.slice(0, pos)
      row.append(caret)
      if (pos < text.length) break
      i++
      pos = 0
      credit -= Math.min(4, 240 / rows.length)
    }
    if (caret.isConnected && credit < 1) {
      const offset = caret.getBoundingClientRect().bottom - body.getBoundingClientRect().bottom
      if (offset > 0) body.scrollTop += offset + 16
      fx?.pulse()
    }
    if (i === rows.length) {
      handlers.abort()
      setTimeout(finish, 420)
    } else frame = requestAnimationFrame(step)
  }
  frame = requestAnimationFrame(step)
}

function showChanges(feed, patches, korean) {
  const previous = feed.querySelector('.edits')
  const key = JSON.stringify(patches)
  if (previous?.patchKey === key) return
  const edits = node('div', 'edits')
  edits.patchKey = key
  const files = patches.flatMap((p) => p.split(/^diff --git /m).filter(Boolean))
  for (const part of files.slice(-12)) {
    const [paths, ...lines] = part.split('\n')
    const file = paths.split(' b/').at(-1)
    let plus = 0,
      minus = 0,
      old = 0,
      next = 0,
      hunk = false
    const details = node('details', 'fileEdit'),
      title = node('summary', ''),
      body = node('div', 'diffBody')
    for (const line of lines) {
      const start = line.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/)
      if (start) {
        old = Number(start[1])
        next = Number(start[2])
        hunk = true
        continue
      }
      if (!hunk || !/^[+ -]/.test(line)) continue
      const add = line[0] === '+',
        del = line[0] === '-'
      if (add) plus++
      if (del) minus++
      const a = add ? '' : String(old++),
        b = del ? '' : String(next++)
      if (body.childElementCount >= 240) continue
      const row = node('div', add ? 'insert' : del ? 'delete' : 'context')
      row.append(
        node('span', '', a),
        node('span', '', b),
        node('b', '', line[0]),
        node('code', '', line.slice(1)),
      )
      body.append(row)
    }
    if (!plus && !minus) continue
    if (body.childElementCount === 240)
      body.append(node('small', '', korean ? '처음 240줄 표시' : 'Showing first 240 lines'))
    title.append(
      node('strong', '', file),
      node('span', 'plus', '+' + plus),
      node('span', 'minus', '−' + minus),
    )
    const viewport = node('div', 'liveViewport')
    viewport.append(body)
    details.append(title, viewport)
    edits.append(details)
  }
  if (edits.lastElementChild) edits.lastElementChild.open = true
  if (previous) previous.replaceWith(edits)
  else feed.append(edits)
  if (!reduce.matches && edits.lastElementChild) {
    const active = edits.lastElementChild
    typeEdit(active, active.querySelector('.diffBody'))
    animate(
      edits.lastElementChild,
      { opacity: [0, 1], y: [7, 0] },
      { duration: 0.3, ease: [0.16, 1, 0.3, 1] },
    )
  }
}

async function revealIcon(icon, img, remove) {
  try {
    await img.decode()
    if (!icon.isConnected || reduce.matches || document.hidden || !window.drawFileEffect) return
    const canvas = node('canvas', '')
    canvas.width = canvas.height = 120
    const ctx = canvas.getContext('2d')
    if (!window.drawFileEffect(ctx, img, 0, remove)) return
    icon.append(canvas)
    img.hidden = true
    const start = performance.now()
    function step(now) {
      const t = Math.max(0, (now - start) / 720)
      if (t >= 1 || reduce.matches || document.hidden || !icon.isConnected) {
        canvas.remove()
        img.hidden = false
        return
      }
      window.drawFileEffect(ctx, img, t * t * (3 - 2 * t), remove)
      requestAnimationFrame(step)
    }
    requestAnimationFrame(step)
  } catch {
    img.hidden = false
  }
}

function fileEvents(feed, steps, korean, complete) {
  const changes = steps.flatMap((step) =>
    (step.changes || []).map((change) => ({ ...change, id: step.id })),
  )
  if (!changes.length) return
  let strip = feed.querySelector('.fileEvents')
  if (!strip) {
    strip = node('div', 'fileEvents')
    feed.append(strip)
  }
  const visible = complete ? changes : changes.slice(-4)
  const keys = new Set(visible.map((c) => c.id + ':' + c.path))
  for (const child of [...strip.children]) if (!keys.has(child.dataset.key)) child.remove()
  for (const change of visible) {
    const key = change.id + ':' + change.path
    if ([...strip.children].some((c) => c.dataset.key === key)) continue
    const remove = change.action === 'delete',
      folder = change.kind === 'folder'
    const tile = node('div', 'fileEvent'),
      icon = node('div', 'objectIcon'),
      img = node('img', '')
    tile.dataset.key = key
    tile.dataset.action = change.action
    img.src = folder ? '/activity-folder.png' : '/activity-file.png'
    img.alt = ''
    icon.append(img, node('b', '', remove ? '−' : '+'))
    const text = node('div', 'fileCaption')
    const label = korean
      ? (folder ? '폴더 ' : '파일 ') + (remove ? '삭제' : '생성')
      : (folder ? 'Folder ' : 'File ') + (remove ? 'removed' : 'created')
    text.append(node('span', '', label), node('code', '', change.path))
    tile.append(icon, text)
    strip.append(tile)
    if (!reduce.matches) {
      animate(tile, { opacity: [0, 1], y: [7, 0] }, { duration: 0.36 })
      animate(
        icon,
        { scale: [0.82, 1], rotate: [remove ? 5 : -5, 0] },
        { type: 'spring', stiffness: 220, damping: 16 },
      )
      if (visible.indexOf(change) >= visible.length - 4) revealIcon(icon, img, remove)
    }
  }
}
