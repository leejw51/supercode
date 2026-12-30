import { caretTrail } from './caret-trail.js'
import { animate } from 'motion'

const reduce = matchMedia('(prefers-reduced-motion: reduce)')
let live

// The result refresh may insert output and an answer after the active file.
// Follow the actual cursor inside the transcript, never the end of the page.
function followSource(log, caret) {
  if (!log || !caret.isConnected || live?.paused) return
  const box = log.getBoundingClientRect()
  const cursor = caret.getBoundingClientRect()
  if (cursor.top < box.top + 12 || cursor.bottom > box.bottom - 12)
    log.scrollTop += cursor.bottom - box.bottom + Math.min(48, box.height / 4)
}

async function renderKeys(body, caret, chunk = null, reading = false) {
  if (reduce.matches || document.hidden || navigator.connection?.saveData) return
  const target = caret
  if (dock && body.closest('#log')) {
    if (document.querySelector('.typingPreview[open]')) return
    if (chunk) {
      if (dock.actionTimer) {
        if (reading) return
        clearTimeout(dock.actionTimer)
        dock.actionTimer = null
      }
      dock.lastCode = performance.now()
      dock.codeTarget = caret
      if (!showCoffee(false)) {
        const file = body.closest('.fileEdit,.liveCode')?.querySelector('strong')?.textContent
        dock.caption.textContent =
          (reading
            ? document.documentElement.lang === 'ko'
              ? '소스 읽는 중'
              : 'Reading code'
            : document.documentElement.lang === 'ko'
              ? '코드 작성 중'
              : 'Writing code') + (file ? ' · ' + file : '')
      }
    }
    body = dock.label
    caret = dock.anchor
  }
  try {
    if (!window.keyStroke) await window.prepareDust?.()
    if (caret.isConnected && !reduce.matches) await window.keyStroke?.(body, caret, chunk, target)
  } catch {
    // Code and the CSS caret remain usable without WebGL.
  }
}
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
  window.stopKeys?.(old.caret)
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
    if (state.paused) window.stopKeys?.(caret)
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

// Use the same keystroke rhythm for live drafts, diffs and replay. Charge
// elapsed milliseconds, not a percentage of the file per frame.
function typingEnd(clock, text, start, now) {
  if (reduce.matches) return text.length
  clock.credit += Math.max(0, Math.min(60, now - clock.last))
  clock.last = now
  let end = start
  while (end < text.length && clock.credit >= 0) {
    const char = String.fromCodePoint(text.codePointAt(end))
    end += char.length
    clock.credit -= 24 + Math.random() * 14
    if (char === '\n') clock.credit -= 62
    else if (',;:{}'.includes(char)) clock.credit -= 32
  }
  return end
}

export function showCode(log, source) {
  if (!source?.code || !log.offsetWidth) return
  const bottom = log.scrollHeight - log.clientHeight - log.scrollTop < 60
  if (live && !live.panel.isConnected) stopCode()
  const s = (live ??= create(log))
  if (!s.paused) s.indicator.textContent = source.read ? 'READ' : 'LIVE DRAFT'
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
    s.credit = 0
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
    const end = typingEnd(s, s.target, s.shown.length, now)
    if (end > s.shown.length) {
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
      followSource(log, s.caret)
      s.fx?.pulse()
      renderKeys(s.body, s.caret, chunk, s.latest.read)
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
export function showSteps(log, timeline, complete = false, retained = null) {
  const steps = timeline?.steps ?? []
  if (!log.offsetWidth) return
  if (complete && timeline?.preview && !timeline.patches?.length) {
    const preview = node('details', 'fileEdit')
    preview.open = true
    const body = node('div', 'liveBody')
    const source = timeline.preview
    preview.append(node('summary', '', (source.read ? 'Read · ' : 'Draft · ') + source.file), body)
    for (const [i, text] of source.code.split('\n').entries()) {
      const row = node('div', 'liveLine'),
        code = node('code', '')
      paint(code, text)
      row.append(node('span', 'gutter', String(source.line + i)), code)
      body.append(row)
    }
    log.append(preview)
    if (!source.read) typeEdit(preview, body)
  }
  if (!steps.length && !timeline?.patches?.length) return
  if (dock && log.id === 'log') {
    for (const step of steps) {
      for (const change of step.changes || []) {
        const key = JSON.stringify([step.id, change.action, change.path])
        if (dock.seen.has(key)) continue
        dock.seen.add(key)
        dock.receipts.push(change)
      }
      const result =
        step.state === 'failed' ? 'error' : step.state === 'done' && step.build ? 'power' : null
      if (!result || dock.seen.has(step.id)) continue
      dock.seen.add(step.id)
      coffeeResult(result)
    }
  }
  if (dock) playReceipts(dock)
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
  const count = String(steps.at(-1)?.id ?? 0).padStart(2, '0')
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
      typeLabel(row.querySelector('strong'))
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
    const edits = feed.querySelector('.edits') || retained
    feed.replaceChildren(details)
    // A completed run rebuilds the log. Keep the same cursor and animation frame.
    if (edits && timeline.patches?.length) feed.append(edits)
  }
  fileEvents(feed, steps, korean, complete)
  if (timeline.patches?.length) {
    showChanges(feed, timeline.patches, korean)
    const tiles = feed.querySelector('.fileEvents')
    if (tiles && tiles.previousElementSibling?.classList.contains('edits'))
      feed.insertBefore(tiles, feed.querySelector('.edits'))
  }
  for (const file of feed.querySelectorAll('.workFiles code,.fileCaption code')) {
    const target = [...feed.querySelectorAll('.fileEdit')]
      .reverse()
      .find((el) => el.querySelector('strong').textContent === file.textContent)
    if (!target) continue
    file.tabIndex = 0
    file.setAttribute('role', 'button')
    file.title = korean ? '변경 내용 보기' : 'View changes'
    file.onclick = () => {
      target.classList.remove('queuedEdit')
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
  const activeCaret = feed.querySelector('.patchCaret')
  if (activeCaret) followSource(log, activeCaret)
  else if (bottom && !live?.paused) log.scrollTop = log.scrollHeight
}

// Presentation only. Playback never delays execution or sending a new prompt.
function typeEdit(details, body, done = () => {}) {
  if (reduce.matches || document.hidden || !details.open) return done()
  const rows = [...body.querySelectorAll('.insert code, .liveLine code')].filter(
    (el) => el.textContent.length,
  )
  if (!rows.length) return done()
  const original = rows.map((el) => el.textContent)
  const clock = { credit: 0, last: performance.now() }
  const log = details.closest('#log')
  const pending = [...body.children]
  let nextRow = 0
  function revealThrough(target) {
    while (nextRow < pending.length) {
      const row = pending[nextRow++]
      row.classList.remove('pendingCode')
      if (row === target) break
    }
  }
  const caret = node('i', 'liveCaret patchCaret')
  caret.setAttribute('aria-hidden', 'true')
  let fx,
    frame,
    i = 0,
    pos = 0
  try {
    fx = caretTrail(body, caret, reduce)
  } catch {
    /* CSS caret only */
  }
  const handlers = new AbortController()
  details.finishTyping = finish
  let finished = false
  function finish() {
    if (finished) return
    finished = true
    delete details.finishTyping
    handlers.abort()
    cancelAnimationFrame(frame)
    window.stopKeys?.(caret)
    caret.remove()
    fx?.stop()
    for (let j = i; j < rows.length; j++) rows[j].textContent = original[j]
    revealThrough(null)
    details.classList.remove('typingPatch')
    done()
  }
  for (const event of ['pointerdown', 'keydown'])
    details.addEventListener(event, finish, { signal: handlers.signal, passive: true })
  details.classList.add('typingPatch')
  for (const row of rows) row.replaceChildren()
  for (const row of pending) row.classList.add('pendingCode')
  revealThrough(rows[0].parentElement)
  rows[0].append(caret)
  body.scrollTop = 0
  function step(now) {
    if (!details.isConnected || !details.open || reduce.matches) return finish()
    // Bound catch-up per frame so background tabs and GPU warmup never dump the file.
    const pinned = log && log.scrollHeight - log.scrollTop - log.clientHeight < 60
    let chunk = ''
    const text = original[i]
    const end = typingEnd(clock, text, pos, now)
    if (end > pos) {
      chunk = text.slice(pos, end)
      pos = end
      const row = rows[i]
      if (row.parentElement.classList.contains('pendingCode')) revealThrough(row.parentElement)
      row.textContent = text.slice(0, pos)
      row.append(caret)
      if (pos === text.length) {
        i++
        pos = 0
        if (i < rows.length) {
          chunk += '\n'
          clock.credit -= 93
        }
      }
    }
    if (caret.isConnected && chunk) {
      const offset = caret.getBoundingClientRect().bottom - body.getBoundingClientRect().bottom
      if (offset > 0) body.scrollTop += offset + 16
      if (pinned) log.scrollTop = log.scrollHeight
      followSource(log, caret)
      fx?.pulse()
      renderKeys(body, caret, chunk)
    }
    if (i === rows.length) {
      revealThrough(null)
      handlers.abort()
      setTimeout(finish, 480)
    } else frame = requestAnimationFrame(step)
  }
  frame = requestAnimationFrame(step)
}

function showChanges(feed, patches, korean) {
  const previous = feed.querySelector('.edits')
  const key = JSON.stringify(patches)
  if (previous?.patchKey === key) return
  // Progress snapshots are cumulative. Keep the active caret and enqueue only
  // new files, even when the final snapshot arrives during a previous edit.
  const append = previous?.patches?.every((p, i) => p === patches[i])
  const edits = append ? previous : node('div', 'edits')
  const added = patches.slice(edits.patches?.length ?? 0)
  edits.patches = patches.slice()
  edits.patchKey = key
  if (!append) {
    if (previous) previous.replaceWith(edits)
    else feed.append(edits)
  }
  const files = added.flatMap((p) => p.split(/^diff --git /m).filter(Boolean))
  for (const part of files) {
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
    if (plus && !reduce.matches && !document.hidden) details.classList.add('queuedEdit')
    else details.open = true
  }
  playNextEdit(edits)
}

function playNextEdit(edits) {
  if (!edits.isConnected || edits.querySelector('.typingPatch')) return
  const active = edits.querySelector('.queuedEdit')
  if (!active) return
  const log = edits.closest('#log')
  const follow = log && log.scrollHeight - log.scrollTop - log.clientHeight < 60
  active.classList.remove('queuedEdit')
  active.open = true
  typeEdit(active, active.querySelector('.diffBody'), () => {
    queueMicrotask(() => playNextEdit(edits))
  })
  if (follow) log.scrollTop = log.scrollHeight
  const caret = active.querySelector('.patchCaret')
  if (caret) followSource(log, caret)
  if (!reduce.matches)
    animate(active, { opacity: [0, 1], y: [7, 0] }, { duration: 0.3, ease: [0.16, 1, 0.3, 1] })
}

async function revealIcon(icon, img, remove) {
  try {
    await Promise.all([img.decode(), window.prepareDust?.()])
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

// Reveal labels in character steps without changing link text or layout.
function typeLabel(el) {
  if (!el || reduce.matches || document.hidden) return
  const count = Math.max(1, Array.from(el.textContent).length)
  el.animate([{ clipPath: 'inset(0 100% 0 0)' }, { clipPath: 'inset(0 0 0 0)' }], {
    duration: Math.min(900, Math.max(300, 38 * count)),
    easing: 'steps(' + count + ', end)',
  })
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
    const modify = change.action === 'edit'
    const remove = change.action === 'delete',
      folder = change.kind === 'folder'
    const tile = node('div', 'fileEvent'),
      icon = node('div', 'objectIcon'),
      img = node('img', '')
    tile.dataset.key = key
    tile.dataset.action = change.action
    img.src = folder ? '/activity-folder.png' : '/activity-file.png'
    img.alt = ''
    icon.append(img, node('b', '', remove ? '−' : modify ? '✎' : '+'))
    const text = node('div', 'fileCaption')
    const label = korean
      ? (folder ? '폴더 ' : '파일 ') + (remove ? '삭제' : modify ? '수정' : '생성')
      : (folder ? 'Folder ' : 'File ') + (remove ? 'removed' : modify ? 'modified' : 'created')
    text.append(node('span', '', label), node('code', '', change.path))
    tile.append(icon, text)
    strip.append(tile)
    typeLabel(text.querySelector('span'))
    typeLabel(text.querySelector('code'))
    if (!complete && !reduce.matches) {
      animate(tile, { opacity: [0, 1], y: [7, 0] }, { duration: 0.36 })
      animate(
        icon,
        { scale: [0.82, 1], rotate: [remove ? 5 : -5, 0] },
        { type: 'spring', stiffness: 220, damping: 16 },
      )
      if (visible.indexOf(change) >= visible.length - 4) {
        revealIcon(icon, img, remove)
        // Fragments condense into the icon on creation and peel away on deletion.
        for (let j = 0; j < 22; j++) {
          const shard = node('i', 'fileShard')
          shard.setAttribute('aria-hidden', 'true')
          tile.append(shard)
          const y = Math.sin(j * 2.4) * 28
          const path = [
            { transform: 'translate(0,0) scale(.2)', opacity: 0 },
            { transform: 'translate(38px,' + y + 'px) scale(1)', opacity: 1 },
            {
              transform: 'translate(' + (80 + j * 7) + 'px,' + y * 0.55 + 'px) scaleX(2)',
              opacity: 0,
            },
          ]
          shard.animate(remove ? path : path.reverse(), {
            duration: 460 + j * 11,
            delay: (j % 5) * 22,
            easing: 'cubic-bezier(.22,.68,.32,1)',
          }).onfinish = () => shard.remove()
        }
      }
    }
  }
}

// Replay in a separate view so opening it never replaces the active editor.
export function installTypingPreview(anchor) {
  if (!anchor) return
  const trigger = node('button', 'typingPreviewButton', '⌨')
  trigger.type = 'button'
  trigger.title = 'Typing preview · 타이핑 미리보기'
  trigger.setAttribute('aria-label', trigger.title)
  anchor.before(trigger)
  trigger.onclick = () => {
    const ko = document.documentElement.lang === 'ko'
    const dialog = node('dialog', 'typingPreview')
    const header = node('div', 'row')
    const play = node('button', '', ko ? '다시 재생' : 'Replay')
    const close = node('button', '', ko ? '닫기' : 'Close')
    const feed = node('div', 'workFeed')
    const latest = document.querySelector('#log .edits:last-of-type')?.patchKey
    const patches = latest ? JSON.parse(latest).filter((p) => /^\+[^+]/m.test(p)) : []
    const sample = `fn sort(values: &mut [i32]) {
    if values.len() < 2 { return; }
    let pivot = values.len() / 2;
    values.select_nth_unstable(pivot);
    let (left, right) = values.split_at_mut(pivot);
    sort(left);
    sort(&mut right[1..]);
}

fn main() {
    let mut values = [7, 2, 9, 4, 5];
    sort(&mut values);
    println!("{values:?}");
}`
    header.append(
      node(
        'strong',
        '',
        patches.length ? (ko ? '최근 수정' : 'Latest edit') : ko ? '타이핑 예시' : 'Typing sample',
      ),
      play,
      close,
    )
    dialog.append(header, feed)
    if (reduce.matches)
      dialog.append(
        node(
          'p',
          '',
          ko ? '기기의 동작 줄이기가 켜져 있습니다.' : 'Reduced motion is enabled on this device.',
        ),
      )
    document.body.append(dialog)
    dialog.onclose = () => dialog.remove()
    close.onclick = () => dialog.close()
    play.onclick = () => {
      feed.replaceChildren()
      showChanges(
        feed,
        patches.length
          ? patches
          : [
              'diff --git a/sort.rs b/sort.rs\n@@ -0,0 +1,14 @@\n+' +
                sample.replaceAll('\n', '\n+'),
            ],
        ko,
      )
    }
    dialog.showModal()
    window.prepareDust?.()
    play.click()
  }
}

// Keep one visible keyboard for the whole run, even before the first tool call.
let dock
function coffeeArt() {
  const cup = node('div', 'coffeeArt')
  cup.innerHTML = `<svg viewBox="0 0 128 134" fill="none" aria-hidden="true">
    <defs>
      <linearGradient id="porcelain" x1="0" y1="0" x2="1" y2=".25">
        <stop stop-color="#4bbeb9"/><stop offset=".18" stop-color="#effffb"/><stop offset=".52" stop-color="#adf3e7"/><stop offset="1" stop-color="#307f91"/>
      </linearGradient>
    </defs>
    <ellipse cx="61" cy="106" rx="50" ry="13" fill="#163944" stroke="#66dada"/>
    <ellipse cx="61" cy="104" rx="43" ry="9" fill="#081d2a" stroke="#3b8a95"/>
    <path d="M91 60C129 48 116 92 89 88" stroke="url(#porcelain)" stroke-width="8"/>
    <path d="M23 54Q24 106 61 106T99 54" fill="url(#porcelain)"/>
    <ellipse cx="61" cy="54" rx="38" ry="12" fill="#e3fff8"/>
    <ellipse class="coffeeSurface" cx="61" cy="55" rx="34" ry="9" fill="#743719" stroke="#f7b768" stroke-width="2"/>
    <path d="M38 56 Q49 45 63 53 T85 53 Q78 61 58 56 T38 56" fill="#ffca83"/>
    <path class="latteHeart" d="M59 59 Q41 53 54 51 Q60 51 61 54 Q68 48 72 53 Q73 56 59 59" fill="#fff3cb"/>
    <path d="M53 79l-7 5 7 5m16-10 7 5-7 5m-5-13-6 16" stroke="#155269" stroke-width="3" stroke-linejoin="round"/>
    <g class="coffeeSteam" stroke-linecap="round" stroke-width="3.3">
      <path d="M44 41C27 26 56 28 44 12"/><path d="M60 43C80 26 44 28 64 7"/><path d="M78 39C67 30 91 25 79 16"/>
    </g>
  </svg>`
  return cup
}
export function coffeeResult(kind = 'error') {
  if (!dock || document.hidden || reduce.matches) return
  if (kind === 'error' && dock.panel.dataset.scene === 'error' && dock.until > performance.now())
    return
  clearTimeout(dock.actionTimer)
  dock.actionTimer = null
  dock.until = performance.now() + 2100
  dock.panel.dataset.boost = String(performance.now())
  dock.panel.dataset.scene = kind
  const ko = document.documentElement.lang === 'ko'
  dock.caption.textContent =
    kind === 'power'
      ? ko
        ? '빌드 성공 · 카페인 충전!'
        : 'Build passed · Caffeine Power!'
      : ko
        ? '오류 발생 · 커피가 필요해요'
        : 'Error · Need coffee'
  animate(dock.caption, { opacity: [0.3, 1] }, { duration: 0.32 })
}

function showCoffee(waiting) {
  if (dock.until > performance.now()) return true
  const scene = waiting ? 'coffee' : 'work'
  if (dock.panel.dataset.scene !== scene) {
    dock.panel.dataset.scene = scene
    if (waiting)
      dock.caption.textContent =
        document.documentElement.lang === 'ko'
          ? '커피 타임 · AI 응답 대기 중'
          : 'Coffee time · Waiting for AI'
  }
  return waiting
}

function playReceipts(state) {
  if (state !== dock || state.receiptTimer || !state.receipts.length) return
  const { action, path } = state.receipts.shift()
  const chars = Array.from(action + ' ' + path)
  let n = 0
  function next() {
    if (state !== dock) return
    const end = Math.min(chars.length, n + Math.ceil(chars.length / 24))
    const part = n === end ? '\n' : chars.slice(n, end).join('')
    state.receipt.textContent = chars.slice(0, end).join('') + (n === end ? ' ↵' : '▍')
    if (!state.actionTimer && performance.now() - (state.lastCode ?? -Infinity) > 160)
      renderKeys(state.label, state.anchor, part)
    state.receiptTimer =
      n === end
        ? setTimeout(() => {
            state.receiptTimer = null
            state.receipt.textContent = ''
            playReceipts(state)
          }, 350)
        : setTimeout(next, 37)
    n = end
  }
  next()
}

// A visual action receipt. No synthetic command is sent to a shell.
function typeAction(state, step) {
  const name = (actions[step.kind] || actions.search)[0].toLowerCase()
  const path = step.files?.[0]
  state.codeTarget = null
  const title = name
  let i = 0
  clearTimeout(state.actionTimer)
  const next = () => {
    if (state !== dock) return
    const done = i === title.length
    const end = Math.min(title.length, i + 1)
    const part = done ? '\n' : title.slice(i, end)
    state.caption.textContent =
      title.slice(0, end) + (done ? ' ↵' + (path ? '  ·  ' + path : '') : '▍')
    renderKeys(state.label, state.anchor, part)
    i = end
    state.actionTimer = done
      ? setTimeout(() => {
          state.actionTimer = null
        }, 300)
      : setTimeout(next, 65)
  }
  next()
}
export function taskKeys(log, busy, step, waiting = !step, preserve = false) {
  if (dock?.closeTimer && busy) {
    // Keep the old result readable without sending its keystrokes to a new task.
    for (const file of log.querySelectorAll('.queuedEdit')) {
      file.classList.remove('queuedEdit')
      file.open = true
    }
    for (const file of log.querySelectorAll('.typingPatch')) file.finishTyping?.()
    taskKeys(log, false)
  }
  if (
    !busy &&
    preserve &&
    dock &&
    !reduce.matches &&
    !document.hidden &&
    (dock.until > performance.now() ||
      dock.receiptTimer ||
      dock.actionTimer ||
      log.querySelector('.typingPatch,.queuedEdit'))
  ) {
    clearTimeout(dock.closeTimer)
    dock.closeTimer = setTimeout(() => taskKeys(log, false, null, false, true), 100)
    return
  }
  if (!busy || reduce.matches || navigator.connection?.saveData) {
    if (dock) {
      clearInterval(dock.timer)
      clearTimeout(dock.receiptTimer)
      clearTimeout(dock.actionTimer)
      dock.actionTimer = null
      clearTimeout(dock.closeTimer)
      const { panel, anchor } = dock
      dock = null
      const finish = () => {
        window.stopKeys?.(anchor)
        panel.remove()
      }
      if (reduce.matches || document.hidden || !panel.offsetWidth) return finish()
      panel.classList.add('departing')
      animate(panel, { opacity: 0 }, { duration: 0.41, ease: [0.72, 0, 0.9, 0.35] }).then(finish)
    }
    return
  }
  if (!dock) {
    log.parentElement?.querySelector('.taskKeys.departing')?.remove()
    const panel = node('div', 'liveViewport taskKeys')
    const label = node('div', 'keyStatus')
    const anchor = node('i', 'keyPulse')
    const caption = node('span', '')
    const receipt = node('span', 'fileReceipt')
    label.append(anchor, caption, receipt)
    const cup = coffeeArt()
    panel.append(label, cup)
    panel.setAttribute('aria-hidden', 'true')
    const pinned = log.scrollHeight - log.scrollTop - log.clientHeight < 60
    log.after(panel)
    if (pinned) log.scrollTop = log.scrollHeight
    animate(panel, { opacity: [0, 1] }, { duration: 0.28, ease: [0.15, 0.87, 0.18, 1] })
    dock = { panel, label, anchor, caption, receipt, receipts: [], seen: new Set() }
    dock.timer = setInterval(() => {
      if (!panel.isConnected || reduce.matches) return taskKeys(log, false)
      if (document.hidden || !panel.offsetWidth || document.querySelector('.typingPreview[open]'))
        return
      if (
        !dock.actionTimer &&
        !dock.closeTimer &&
        performance.now() - (dock.lastCode ?? -Infinity) >= 350
      )
        showCoffee(dock.waiting)
      if (
        dock.codeTarget &&
        (!dock.codeTarget.isConnected || performance.now() - dock.lastCode > 500) &&
        !dock.actionTimer &&
        dock.panel.dataset.scene === 'work'
      ) {
        dock.codeTarget = null
        dock.caption.textContent =
          dock.status || (document.documentElement.lang === 'ko' ? '작업 중' : 'Working')
      }
      // Restore the resting pose after a hidden tab or a preview dialog.
      if (!panel.querySelector('.keyStage')) renderKeys(label, anchor)
    }, 500)
    renderKeys(label, anchor)
  }
  dock.waiting = waiting
  dock.status = actions[step?.kind]?.[document.documentElement.lang === 'ko' ? 1 : 0]
  if (dock.until > performance.now()) return
  if (log.querySelector('.typingPatch')) {
    if (step?.id) dock.lastStep = step.id
    return
  }
  if (step?.id && step.id !== dock.lastStep) {
    dock.lastStep = step.id
    showCoffee(false)
    typeAction(dock, step)
    return
  }
  if (dock.actionTimer || performance.now() - (dock.lastCode ?? -Infinity) < 350) return
  if (showCoffee(waiting)) return
  const ko = document.documentElement.lang === 'ko'
  const action = actions[step?.kind]?.[ko ? 1 : 0]
  const name = step?.files?.[0]
  dock.caption.textContent = action
    ? [action, name].filter(Boolean).join(' · ')
    : ko
      ? '작업 중'
      : 'Working'
}
