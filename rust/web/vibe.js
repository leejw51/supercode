import { gridLayout } from './vibe-layout.js'
import { showMode, eraseButton, confirmClear } from './vibe-controls.js'
import { watchGridSize } from './terminal-fit.js'
import { dispatchEffects } from './vibe-effects.js'
import { Matrix3 } from 'three/src/math/Matrix3.js'
import { Vector2 } from 'three/src/math/Vector2.js'

const $ = (id) => document.getElementById(id)
const node = (tag, cls, text = '') => {
  const n = document.createElement(tag)
  n.className = cls
  n.textContent = text
  return n
}
const guid = (id) => id.replace(/^(........)(....)(....)(....)(.*)$/, '$1-$2-$3-$4-$5')
const reduced = matchMedia('(prefers-reduced-motion: reduce)')
export function vibeShell(tabs, select, openGrid, ensureConnected, defaultFolder, autoConnect, closeNode) {
  const view = $('vibeView'),
    page = $('vibe'),
    world = node('div', 'vsWorld')
  const master = view.querySelector('.vsMaster'),
    masterZoom = $('vibeMasterZoom'),
    goal = $('vibeGoal'),
    run = $('vibeRun'),
    notice = $('vibeNotice')
  const history = $('vibeHistory')
  let latest = 0
  let version = null
  const springs = new WeakMap()
  // Impulse response of an underdamped spring, sampled at 60 Hz.
  const press = Array.from({ length: 37 }, (_, i) => {
    const t = i / 60
    return {
      transform: 'scale(' + (i === 36 ? 1 : 1 - 0.045 * Math.exp(-9 * t) * Math.sin(24 * t)) + ')',
    }
  })
  world.addEventListener(
    'click',
    (e) => {
      const tile = e.target.closest('.vsNode,.vsMaster')
      if (!tile || reduced.matches || dragged || e.target === goal) return
      springs.get(tile)?.cancel()
      springs.set(tile, tile.animate(press, { duration: 600 }))
    },
    true,
  )
  let vertical = false
  view.append(world)
  const effects = dispatchEffects(view, world, reduced)
  let selected,
    timer,
    frame,
    scale = 1,
    width,
    height,
    dragged = false,
    epoch = 0,
    camera = null,
    busy = false
  const cards = new Map(),
    pan = new Vector2(),
    matrix = new Matrix3(),
    points = new Map()
  const grid = gridLayout(master, cards, save)
  let pending = Promise.resolve(),
    saveTimer,
    focusId = null,
    restored = null,
    order = [],
    generation = 0
  function store(fields) {
    const token = generation
    pending = pending
      .then(() => (token === generation ? api('ssh-view', fields) : null))
      .catch(warn)
    return pending
  }
  window.saveSSHView = (open, vibe) => store({ open, vibe })
  function save() {
    clearTimeout(saveTimer)
    if (page.hidden && !focusId) return pending
    // Fit is a mode, not a fixed camera. Recompute it after login or a resize.
    const c = page.hidden ? camera : autoFit ? null : { width, height, scale, pan }
    const layout = {
      order: visibleOrder(),
      positions: grid.snapshot(visibleOrder()),
      group,
      selected: selected?.id,
      focused: focusId,
      camera: c ? [c.width, c.height, c.scale, c.pan.x, c.pan.y] : null,
      vertical,
    }
    return store({ layout })
  }
  function schedule() {
    clearTimeout(saveTimer)
    saveTimer = setTimeout(save, 120)
  }
  window.flushSSHView = save
  function visibleOrder() {
    return [...new Set([...order, ...tabs.keys()])].filter((id) => tabs.has(id))
  }
  function restore(s = {}) {
    vertical = !!s.vertical
    order = s.order || []
    grid.restore(s.positions)
    group = s.group
    restored = tabs.get(s.selected)
    focusId = s.focused || null
    camera = null
    if (s.camera) {
      const [w, h, z, x, y] = s.camera
      camera = { width: w, height: h, scale: z, pan: new Vector2(x, y) }
    }
  }
  let framed = null,
    landscape = false
  function frameNode(target = null) {
    if (framed === target) return
    if (framed === master) goal.blur()
    framed = target
    world.classList.add('vsZooming')
    draw()
  }
  world.addEventListener('transitionend', (e) => {
    if (e.target === world) world.classList.remove('vsZooming')
  })
  function draw() {
    // Temporary framing never modifies the saved grid camera.
    const z = framed
      ? Math.max(
          scale,
          Math.min(2.25, (view.clientWidth - 28) / 264, (view.clientHeight - 28) / 264),
        )
      : scale
    const x = framed ? view.clientWidth / 2 - (framed.offsetLeft + 132) * z : pan.x
    const y = framed ? view.clientHeight / 2 - (framed.offsetTop + 132) * z : pan.y
    matrix.identity().scale(z, z).translate(x, y)
    const m = matrix.elements
    world.style.transform = 'matrix(' + [m[0], m[1], m[3], m[4], m[6], m[7]].join(',') + ')'
    $('vibeScale').textContent = Math.round(z * 100) + '%'
    view.style.backgroundPosition = x + 'px ' + y + 'px, center'
    if (!page.hidden) schedule()
  }
  let autoFit = true
  function fit() {
    frameNode()
    autoFit = true
    const [left, top, right, bottom] = grid.custom ? grid.bounds() : [0, 0, width, height]
    const margin = vertical ? 54 : 20
    scale = Math.max(
      0.001,
      Math.min(
        5,
        (view.clientWidth - margin) / (right - left),
        (view.clientHeight - 20) / (bottom - top),
      ),
    )
    pan.set(
      (view.clientWidth - (left + right) * scale) / 2,
      (view.clientHeight - (top + bottom) * scale) / 2,
    )
    draw()
  }
  function zoom(f, x = view.clientWidth / 2, y = view.clientHeight / 2) {
    frameNode()
    autoFit = false
    const next = Math.max(0.06, Math.min(5, scale * f)),
      p = new Vector2(x, y)
    pan
      .sub(p)
      .multiplyScalar(next / scale)
      .add(p)
    scale = next
    draw()
  }
  $('vibePlus').onclick = () => zoom(1.25)
  $('vibeMinus').onclick = () => zoom(0.8)
  $('vibeFit').onclick = () => {
    if (landscape !== wide()) {
      layout()
      poll()
    } else fit()
  }
  view.onwheel = (e) => {
    if (master.contains(e.target) || inline?.host.contains(e.target)) return
    e.preventDefault()
    const tile = e.target.closest('.vsNode')
    if (tile && !e.ctrlKey && !e.metaKey) {
      const card = cards.get(tile.dataset.id)
      if (card?.preview && inline !== card) card.screen.scrollTop += e.deltaY
      else
        card?.t.term?.scrollLines(
          Math.sign(e.deltaY) * Math.ceil(Math.abs(e.deltaY) / (e.deltaMode === 0 ? 22 : 1)),
        )
      return
    }
    const r = view.getBoundingClientRect()
    zoom(Math.exp(-e.deltaY * 0.002), e.clientX - r.left, e.clientY - r.top)
  }
  const gesture = () => {
    const [a, b] = points.values()
    return [b ? a.clone().lerp(b, 0.5) : a, b ? a.distanceTo(b) : 0]
  }
  const pos = (e) => {
    const r = view.getBoundingClientRect()
    return new Vector2(e.clientX - r.left, e.clientY - r.top)
  }
  view.onpointerdown = (e) => {
    if (!points.size) dragged = false
    if (!points.size && !framed && grid.begin(e, scale)) return
    if (master.contains(e.target) || inline?.host.contains(e.target)) return
    points.set(e.pointerId, pos(e))
    e.target.setPointerCapture(e.pointerId)
  }
  view.onpointermove = (e) => {
    if (grid.track(e)) {
      dragged = true
      autoFit = false
      return
    }
    if (!points.has(e.pointerId)) return
    const [a, d] = gesture()
    points.set(e.pointerId, pos(e))
    const [b, l] = gesture()
    if (d || b.distanceTo(a) > 2) dragged = true
    if (dragged) autoFit = false
    pan.add(b.clone().sub(a))
    if (d) zoom(l / d, b.x, b.y)
    else draw()
  }
  view.onpointerup =
    view.onpointercancel =
    view.onlostpointercapture =
      (e) => {
        grid.end(e)
        points.delete(e.pointerId)
      }
  function pulse(t, outbound) {
    const card = cards.get(t.id)
    if (!card || reduced.matches || page.hidden) return
    const key = outbound ? 'sent' : 'received'
    if (performance.now() - card[key] < 120) return
    card[key] = performance.now()
    const p = node('i', 'vsPacket')
    p.style.offsetPath = 'path("' + card.path + '")'
    p.style.background = outbound ? '#53ffce' : '#88baff'
    world.append(p)
    const animation = p.animate([{ offsetDistance: '0%' }, { offsetDistance: '100%' }], {
      duration: 740,
      direction: outbound ? 'normal' : 'reverse',
    })
    animation.onfinish = () => p.remove()
  }
  // Display each accepted command in full. Never feed preview text into SSH.
  function replay(card, record) {
    if (!record?.command || card.t.prompt) return
    if (card.preview?.step === record.step) {
      card.preview = record
      return
    }
    if (card.preview?.exit != null) {
      const prev = card.preview
      card.scrollback = (
        (card.scrollback || '') +
        card.prompt +
        prev.command +
        '\n' +
        prev.output +
        '\nexit ' +
        prev.exit +
        '\n'
      ).slice(-1800)
    }
    card.preview = record
    showSurface(card)
    const start = performance.now()
    let output,
      elapsed
    const batch = card.batch
    function advance(now) {
      if (
        batch !== card.batch ||
        !card.button.isConnected ||
        card.preview?.step !== record.step ||
        card.t.prompt
      )
        return
      const item = card.preview
      const seconds = Math.floor((now - start) / 1000)
      if (card.exit !== item.exit || output !== item.output || elapsed !== seconds) {
        output = item.output
        elapsed = seconds
        card.exit = item.exit
        card.last = null
        card.screen.classList.add('vsReplay')
        card.screen.replaceChildren(
          node('span', 'vsResult', card.scrollback || ''),
          document.createTextNode((record.source ? '' : card.prompt) + record.command),
        )
        if (item.exit != null) {
          card.screen.append(node('span', 'vsResult', '\n' + item.output + '\nexit ' + item.exit))
          card.finished = card.batch
          pulse(card.t, false)
        } else {
          if (output)
            card.screen.append(node('span', 'vsResult', '\n' + output))
          if (seconds >= 2 && !output) {
            card.screen.append(
              node(
                'span',
                'vsResult',
                '\n' +
                  (korean() ? 'SSH 출력 대기 중' : 'Waiting for SSH output') +
                  ' · ' +
                  seconds +
                  's',
              ),
            )
          }
          card.screen.append(node('i', 'vsCaret', '▏'))
        }
        card.screen.scrollTop = card.screen.scrollHeight
      }
      if (item.exit == null) {
        requestAnimationFrame(advance)
      }
    }
    pulse(card.t, true)
    requestAnimationFrame(advance)
  }
  function paint(card) {
    const { t, screen, status, button } = card,
      term = t.term
    if (inline?.t === t && (t.prompt || !t.ws || !inline.host.contains(t.panel))) release()
    const state = t.prompt
      ? 'Auth'
      : t.ready && t.ws?.readyState === 1
        ? 'Live'
        : t.ws
          ? 'Connecting'
          : 'Offline'
    status.textContent = inline === card ? (korean() ? '입력 중' : 'Typing') : state
    button.dataset.state = state
    if (!button.dataset.phase || button.dataset.phase === 'idle')
      card.activity.textContent = t.cwd || 'Manual SSH'
    if (!term || t.prompt || !t.ws) {
      unmount(card)
      screen.style.visibility = ''
      screen.textContent = t.prompt ? 'Authentication required' : 'Select to connect'
      return
    }
    mount(card)
    showSurface(card)
  }
  function showSurface(card) {
    if (!card.host) return
    const live = inline === card || !card.preview
    if (live && card.host.style.visibility === 'hidden') {
      const term = card.t.term
      term?.write('', () => {
        if (card.t.term !== term) return
        term.scrollToBottom()
        term.refresh(0, term.rows - 1)
      })
    }
    card.host.style.visibility = live ? 'visible' : 'hidden'
    card.screen.style.visibility = live ? 'hidden' : 'visible'
  }
  function mount(card) {
    const { t, button, screen } = card
    if (!card.host?.contains(t.panel)) {
      unmount(card)
      const host = (card.host = node('div', 'vsTerminal'))
      host.dataset.id = t.id
      host.inert = true
      card.hidden = t.panel.hidden
      screen.parentElement.append(host)
      host.append(t.panel)
      t.panel.hidden = false
      // Fit the PTY at the same logical font size as Master. The world handles zoom.
      t.term.options.fontSize = parseFloat(getComputedStyle(goal).fontSize)
      card.stopFit = watchGridSize(t.panel, t.term, t.fit)
      t.term.refresh(0, t.term.rows - 1)
    }
  }
  function unmount(card) {
    if (!card.host) return
    card.stopFit()
    if (inline === card) release()
    if (framed === card.button) frameNode()
    if (card.host.contains(card.t.panel)) {
      card.t.panel.hidden = card.hidden
      $('pty').append(card.t.panel)
      if (card.t.term) card.t.term.options.fontSize = window.sshSize
    }
    card.host.remove()
    card.host = null
  }
  let group = null,
    creating = false
  const pick = $('vibePick')
  function visibleTabs() {
    if (group?.some((id) => !tabs.has(id))) group = null
    return (group || visibleOrder()).map((id) => tabs.get(id))
  }
  function pickSource(side) {
    const korean = document.documentElement.lang === 'ko'
    const sources = $('vibeSources')
    sources.replaceChildren()
    const info = $('vibePickInfo')
    info.textContent = korean
      ? side +
        '×' +
        side +
        ' · 선택한 세션을 포함해 ' +
        side * side +
        '개를 엽니다. 기존 그리드의 세션은 재사용합니다.'
      : side +
        '×' +
        side +
        ' · Open ' +
        side * side +
        ' terminals including the original. Reuse existing grid sessions.'
    // Keep the original grid source first when the SSH tab order changes.
    for (const id of new Set([...(group || []), ...visibleOrder()])) {
      const t = tabs.get(id)
      if (!t || t.admin) continue
      const b = node('button', 'vsSource')
      b.append(
        node('strong', '', t.label || t.host),
        node('small', '', t.user + '@' + t.host + ':' + t.port + ' · ' + t.id.slice(0, 8)),
      )
      b.onclick = async () => {
        if (creating) return
        creating = true
        sources.inert = true
        $('vibePickCancel').disabled = true
        try {
          const ids = await openGrid(t, side)
          if (!ids.length || page.hidden) return
          group = ids
          selected = t
          camera = null
          pick.close()
          layout()
          poll()
        } catch (e) {
          info.textContent = e.message
        } finally {
          creating = false
          sources.inert = false
          $('vibePickCancel').disabled = false
        }
      }
      sources.append(b)
    }
    if (!sources.children.length) {
      info.textContent = korean
        ? '먼저 일반 SSH 세션을 연결하세요.'
        : 'Connect a standard SSH session first.'
      const add = node('button', 'primary', '＋ Add Session')
      add.onclick = () => {
        pick.close()
        $('vibeAdd').click()
      }
      sources.append(add)
    }
    pick.showModal()
  }
  pick.oncancel = (e) => {
    if (creating) e.preventDefault()
  }
  $('vibePickCancel').onclick = () => pick.close()
  $('vibeTwo').onclick = () => pickSource(2)
  $('vibeThree').onclick = () => pickSource(3)
  $('vibeAll').onclick = () => {
    group = null
    camera = null
    layout()
    poll()
  }
  // Move the live xterm, keeping its input, composition and websocket handlers bound to one GUID.
  let inline = null
  function release() {
    if (!inline) return
    const card = inline
    inline = null
    card.t.term?.blur()
    card.button.classList.remove('vsTyping')
    card.host.classList.remove('vsInline')
    card.host.inert = true
    showSurface(card)
  }
  document.addEventListener(
    'pointerdown',
    (event) => {
      if (inline && !inline.host.contains(event.target)) release()
    },
    true,
  )
  function typeHere(card) {
    release()
    const { t, button } = card
    for (const c of cards.values()) c.button.classList.toggle('vsSelected', c === card)
    selected = t
    save()
    mount(card)
    effects.stop(card)
    card.rain?.remove()
    if (card.preview?.exit != null) {
      card.preview = null
      // The tab survives grid changes. Do not replay completed typing on Fit.
      card.t.manualBatch = card.batch
      card.screen.classList.remove('vsReplay')
    }
    inline = card
    card.host.inert = false
    card.host.classList.add('vsInline')
    button.classList.add('vsTyping')
    showSurface(card)
    t.term.focus()
    if (card.button.dataset.phase === 'verified' && card.viewed !== card.batch) {
      card.viewed = card.batch
      t.term.scrollToBottom()
      t.term.refresh(0, t.term.rows - 1)
    }
  }
  function wide() {
    return !vertical && visibleTabs().length > 0 && view.clientWidth > view.clientHeight
  }
  function layout() {
    grid.stopMotion()
    grid.end()
    release()
    for (const card of cards.values()) unmount(card)
    cards.clear()
    world.replaceChildren()
    const list = visibleTabs(),
      count = list.length
    const columns = vertical ? 1 : Math.min(8, Math.max(1, Math.ceil(Math.sqrt(count))))
    const rows = Math.max(1, Math.ceil(count / columns))
    landscape = wide()
    width = columns * 308 - 44 + (landscape ? 308 : 0)
    height = count ? rows * 308 + (landscape ? -20 : 288) : 264
    master.style.left = (landscape ? 0 : width / 2 - 132) + 'px'
    master.style.top = (landscape ? height / 2 - 132 : 0) + 'px'
    $('vibeDirection').textContent = vertical
      ? korean()
        ? '↕ 세로'
        : '↕ Vertical'
      : korean()
        ? '↔ 가로'
        : '↔ Horizontal'
    $('vibeDirection').setAttribute('aria-pressed', String(vertical))
    $('vibeCloseAll').disabled = !tabs.size
    updateMaster()
    world.append(master)
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    svg.setAttribute('width', width)
    svg.setAttribute('height', height)
    world.prepend(svg)
    list.forEach((t, i) => {
      const x = (landscape ? 308 : 0) + (i % columns) * 308,
        y = (landscape ? 0 : 308) + Math.floor(i / columns) * 308
      const button = node('div', 'vsNode'),
        head = node('span', 'vsHead'),
        status = node('small', ''),
        screen = node('pre', 'vsScreen')
      button.dataset.id = t.id
      button.style.setProperty('--beam', ['#66ffd1', '#75caff', '#cb9aff', '#ffbf6d'][i % 4])
      button.style.left = x + 'px'
      button.style.top = y + 'px'
      button.title = guid(t.id)
      button.classList.toggle('vsSelected', t === selected)
      head.append(
        node('b', 'vsNumber', String(i + 1).padStart(2, '0')),
        node('strong', '', (t.admin ? 'sudo · ' : '') + (t.label || t.host)),
        status,
      )
      head.title = korean()
        ? '클릭해서 확대 또는 원래 배율로 복귀'
        : 'Click to zoom in or restore the grid'
      const activity = node('span', 'vsActivity', t.cwd || 'Manual SSH')
      const display = node('div', 'vsDisplay')
      display.append(screen)
      button.append(head, display, activity)
      button.tabIndex = 0
      button.setAttribute('role', 'button')
      button.onkeydown = (e) => {
        if (e.target === button && ['Enter', ' '].includes(e.key)) {
          e.preventDefault()
          button.click()
        }
      }
      const expand = node('button', 'vsExpand', '↗')
      expand.style.left = x + 229 + 'px'
      expand.style.top = y + 5 + 'px'
      expand.title = document.documentElement.lang === 'ko' ? '전체 화면' : 'Full screen'
      expand.setAttribute('aria-label', expand.title + ' · ' + (i + 1))
      expand.onclick = (e) => {
        if (dragged && e.detail) return
        selected = t
        focusId = t.id
        save()
        hide()
        select(t)
      }
      button.onclick = (e) => {
        if (card.host?.contains(e.target)) return
        if (dragged && e.detail) return
        if (!t.ws && !t.admin) {
          ensureConnected([t], () => !page.hidden && cards.has(t.id)).catch(warn)
          paint(card)
        } else if (!t.term || t.prompt || t.ws?.readyState !== 1) expand.click()
        else {
          if (head.contains(e.target)) frameNode(framed === button ? null : button)
          else if (framed !== button) frameNode()
          typeHere(card)
        }
      }
      const copy = node('button', 'vsCopy', '⧉')
      copy.style.left = x + 201 + 'px'
      copy.style.top = y + 5 + 'px'
      copy.title = (korean() ? 'GUID 복사' : 'Copy GUID') + ' · ' + guid(t.id)
      copy.setAttribute('aria-label', (korean() ? 'GUID 복사' : 'Copy GUID') + ' · ' + (i + 1))
      copy.onclick = async (e) => {
        if (dragged && e.detail) return
        try {
          await navigator.clipboard.writeText(guid(t.id))
          copy.textContent = '✓'
          setTimeout(() => (copy.textContent = '⧉'), 1500)
        } catch {
          window.prompt(korean() ? 'GUID를 복사하세요' : 'Copy GUID', guid(t.id))
        }
      }
      const erase = node('button', 'vsErase')
      eraseButton(
        erase,
        (korean() ? '노드 삭제' : 'Delete node') + ' · ' + (i + 1),
      )
      erase.style.left = x + 174 + 'px'
      erase.style.top = y + 5 + 'px'
      erase.onclick = async (e) => {
        if ((dragged && e.detail) || busy || !$('vibeStop').hidden) return
        if (!(await confirmClear('delete', card.prompt.slice(0, 2)))) return
        if (tabs.get(t.id) !== t || busy || !$('vibeStop').hidden) return
        busy = true
        try {
          await closeNode(t)
          if (notice.value === t.id) notice.value = ''
          if (selected === t) selected = null
          if (focusId === t.id) focusId = null
          if (group) group = group.filter((id) => id !== t.id)
          if (!group?.length) group = null
          refresh()
          schedule()
          await poll()
        } catch (error) {
          warn(error)
        } finally {
          busy = false
          updateMaster()
        }
      }
      const clear = node('button', 'vsNodeClear', 'CLEAR')
      clear.title = (korean() ? '노드 컨텍스트 삭제' : 'Clear node context') + ' · ' + (i + 1)
      clear.setAttribute('aria-label', clear.title)
      clear.style.left = x + 201 + 'px'
      clear.style.top = y + 240 + 'px'
      clear.onclick = (e) => {
        if (!dragged || !e.detail) clearHistory('node', card)
      }
      world.append(button, erase, copy, expand, clear)
      const stand = node('div', 'vsStand')
      stand.style.left = x + 84 + 'px'
      stand.style.top = y + 263 + 'px'
      world.append(stand)
      const mid = width / 2,
        target = x + 132
      const sign = target < mid ? 1 : -1
      const side = target + sign * (154 + ((i % 3) - 1) * 5)
      const end = target + sign * 132
      const center = height / 2
      const lane = y + 132 < center ? y + 298 : y - 10
      const path = landscape
        ? x === 308
          ? `M264 ${center} C294 ${center} 278 ${y + 132} 308 ${y + 132}`
          : `M264 ${center} C295 ${center} 269 ${lane} 318 ${lane} S${x - 22} ${lane} ${x - 22} ${lane} C${x - 10} ${lane} ${x - 30} ${y + 132} ${x} ${y + 132}`
        : y === 308
          ? `M ${mid} 264 C ${mid} 294 ${target} 278 ${target} ${y}`
          : `M ${mid} 264 C ${mid} 291 ${side} 273 ${side} 316 S ${side} ${y + 130} ${end} ${y + 130}`
      const wire = document.createElementNS(svg.namespaceURI, 'path')
      wire.setAttribute('d', path)
      wire.style.stroke = button.style.getPropertyValue('--beam')
      wire.style.opacity = '0.52'
      svg.append(wire)
      const stop = node('button', 'vsAbort', korean() ? '■ 중지' : '■ Stop')
      stop.hidden = true
      stop.style.left = x + 201 + 'px'
      stop.style.top = y + 240 + 'px'
      stop.setAttribute('aria-label', korean() ? i + 1 + '번 노드 중지' : 'Stop worker ' + (i + 1))
      stop.onclick = () => api('vibe-stop', { id: t.id }).then(poll).catch(warn)
      world.append(stop)
      const card = {
        t,
        button,
        screen,
        status,
        activity,
        path,
        wire,
        originalPath: path,
        erase,
        clear,
        parts: [
          [button, 0, 0],
          [stand, 84, 263],
          [erase, 174, 5],
          [copy, 201, 5],
          [expand, 229, 5],
          [stop, 201, 240],
          [clear, 201, 240],
        ],
        stop,
        prompt: String(i + 1).padStart(2, '0') + '> ',
      }
      cards.set(t.id, card)
      paint(card)
    })
    grid.apply()
    $('vibeAll').hidden = !group
    $('vibeTwo').setAttribute('aria-pressed', String(group?.length === 4))
    $('vibeThree').setAttribute('aria-pressed', String(group?.length === 9))
    $('vibeCount').textContent = tabs.size + ' / 64'
    $('vibeAdd').disabled = tabs.size >= 64
    $('vibeStatus').textContent = count
      ? korean()
        ? '터미널 클릭으로 입력 · 배경을 끌어 이동'
        : 'Select a terminal to type · Drag to pan'
      : korean()
        ? 'SSH 세션을 추가해 시작하세요'
        : 'Add an SSH connection to begin'
    fit()
  }
  function refresh() {
    if (page.hidden) return
    const list = visibleTabs()
    if (cards.size !== list.length || list.some((t) => !cards.has(t.id))) layout()
    updateMaster()
    for (const c of cards.values()) paint(c)
  }
  function restoreCamera() {
    if (!view.clientWidth || !view.clientHeight) return
    if (camera && camera.width === width && camera.height === height) {
      autoFit = false
      scale = camera.scale
      pan.copy(camera.pan)
      draw()
    }
    camera = null
  }
  function show(t) {
    const focused = tabs.get(focusId)
    focusId = null
    t = restored || t
    restored = null
    if (group && !group.includes(t?.id)) group = null
    selected = t
    page.hidden = false
    visibleTabs().forEach(autoConnect)
    layout()
    // Navigation can mount the SSH page before Leptos reveals its parent.
    restoreCamera()
    size = view.clientWidth + 'x' + view.clientHeight
    view.focus()
    clearInterval(timer)
    timer = setInterval(refresh, 300)
    poll()
    if (focused?.term) {
      focusId = focused.id
      hide()
      select(focused)
    }
  }
  function hide() {
    watchBatch(null)
    grid.stopMotion()
    grid.end()
    $('vibeConfirm').close()
    showProgress()
    frameNode()
    release()
    if (!page.hidden) {
      camera = autoFit ? null : { width, height, scale, pan: pan.clone() }
      if (saveTimer) save()
    }
    epoch++
    page.hidden = true
    clearInterval(timer)
    clearTimeout(frame)
    points.clear()
    for (const card of cards.values()) unmount(card)
    cards.clear()
    jump.hidden = meter.hidden = true
    updateStrip([])
    world.replaceChildren()

    pick.close()
    $('vibeSources').replaceChildren()
  }
  let size = ''
  new ResizeObserver(() => {
    const next = view.clientWidth + 'x' + view.clientHeight
    if (!page.hidden && framed) draw()
    else if (!page.hidden && autoFit && size && size !== next) {
      if (!inline && landscape !== wide()) {
        layout()
        poll()
      } else fit()
      restoreCamera()
    }
    if (!page.hidden) size = next
  }).observe(view)
  $('vibeExit').onclick = () => $('shell').click()
  $('vibeAdd').onclick = () => $('addHost').click()
  document.addEventListener('keydown', (e) => {
    if (master.contains(e.target) || inline?.host.contains(e.target)) return
    if ($('vibeModeInfo').matches(':popover-open')) return
    if (!page.hidden && e.key === 'Escape' && !document.querySelector('dialog[open]')) {
      e.preventDefault()
      $('vibeExit').click()
    }
  })
  const korean = () => document.documentElement.lang === 'ko'
  const available = () =>
    visibleTabs().flatMap((t, i) =>
      !t.admin && t.ready && !t.prompt && t.ws?.readyState === 1 ? [{ id: t.id, slot: i + 1 }] : [],
    )
  function arrange(toggle) {
    const before = grid.capture()
    grid.arrange()
    if (toggle) vertical = !vertical
    camera = null
    framed = null
    world.classList.remove('vsZooming')
    layout()
    grid.animateFrom(before)
    save()
    poll()
  }
  $('vibeArrange').onclick = () => arrange(false)
  $('vibeDirection').onclick = () => arrange(true)
  let optionKey
  notice.onchange = updateMaster
  function updateMaster() {
    const live = available(),
      n = live.length,
      ko = korean()
    $('vibeStop').textContent = ko ? '모두 중지' : 'Stop all'
    $('vibeFit').textContent = ko ? '화면 맞춤' : 'Fit'
    $('vibeArrange').textContent = ko ? '정렬' : 'Arrange'
    $('vibeArrange').title = ko
      ? '노드 상단을 끌어 이동 · 정렬하면 번호순으로 배치'
      : 'Drag node headers to move. Arrange restores number order.'
    $('vibeClear').title = ko ? '마스터와 모든 노드 기록 지우기' : 'Clear all Vibe Shell history'
    $('vibeHome').textContent = ko ? '기본 폴더로' : 'Default folders'
    $('vibeHome').disabled = busy || !cards.size || !$('vibeStop').hidden
    $('vibeCloseAll').textContent = ko ? 'SSH 세션 모두 닫기' : 'Close all SSH sessions'
    $('vibeExit').textContent = ko ? 'SSH 화면으로' : 'Back to SSH'
    const chosen = notice.value
    const target = live.find((t) => t.id === chosen)
    const key = JSON.stringify([ko, live, chosen])
    if (key !== optionKey) {
      optionKey = key
      const options = [new Option(ko ? '자동 배분 · ' + n + '대' : 'Auto assign · ' + n, '')]
      for (const t of live) {
        options.push(new Option((ko ? '노드 ' : 'Node ') + String(t.slot).padStart(2, '0'), t.id))
      }
      if (chosen && !target) {
        const offline = new Option(ko ? '연결 끊김' : 'Offline', chosen)
        offline.disabled = true
        options.push(offline)
      }
      notice.replaceChildren(...options)
      notice.value = chosen
      notice.setAttribute('aria-label', ko ? '작업을 맡길 컴퓨터' : 'Assign to')
    }
    notice.disabled = busy
    masterZoom.title = ko ? '마스터 확대' : 'Zoom in on Master'
    goal.placeholder = chosen
      ? ko
        ? '선택한 노드에 할 일을 입력하세요'
        : 'Describe the task for this node'
      : ko
        ? '목표를 입력하면 AI가 나눠서 작업해요.\n직접 지정하려면 줄마다 입력하세요.\n01: 서버 구현\n02: 화면 구현'
        : 'Describe a goal for AI to divide, or assign by number:\n01: Build the API\n02: Build the UI'
    if (!n && !chosen)
      goal.placeholder = ko
        ? '먼저 세션 추가를 눌러 SSH에 연결하세요.\n그다음 여기에 목표를 입력하세요.'
        : 'Add an SSH session to connect a computer. Then describe your goal here.'
    const caption = ko ? '실행 ↑' : 'Run ↑'
    if (run.textContent !== caption) run.textContent = caption
    run.title = ko
      ? '빈 입력 또는 run은 AI가 각 프로젝트에 맞는 실행 방법을 선택합니다'
      : 'For run or an empty prompt, AI chooses how to run each project'
    run.disabled = !n || (chosen && !target) || busy || !$('vibeStop').hidden
  }
  // Keep the textarea stationary throughout native focus, selection and IME input.
  masterZoom.onclick = (e) => {
    if (!dragged || !e.detail) frameNode(master)
  }
  document.addEventListener('click', (e) => {
    if (
      master.contains(e.target) ||
      $('workerStrip').contains(e.target) ||
      e.target.closest('.vsJump, .vsErase, .vsNodeClear, #vibeConfirm')
    )
      return
    if (framed && !framed.contains(e.target) && !inline?.host.contains(e.target)) frameNode()
  })
  // WebKit can send a line break without a usable Enter keydown (IME or virtual keyboard).
  let shiftEnter = false
  master.onkeydown = (e) => {
    shiftEnter = e.key === 'Enter' && e.shiftKey
    if (e.key === 'Escape' && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault()
      e.stopPropagation()
      frameNode()
      view.focus()
      return
    }
    if (e.target !== goal || e.key !== 'Enter' || shiftEnter || e.isComposing || e.keyCode === 229) return
    e.preventDefault()
    if (!e.repeat && goal.value.trim()) submitGoal()
  }
  goal.onkeyup = goal.onblur = () => { shiftEnter = false }
  goal.onbeforeinput = (e) => {
    if (e.isComposing || shiftEnter || !e.cancelable || !goal.value.trim()) return
    if (e.inputType !== 'insertLineBreak' && e.inputType !== 'insertParagraph') return
    e.preventDefault()
    submitGoal()
  }
  function masterStatus(text) {
    const status = $('vibeStatus')
    delete status.dataset.result
    status.textContent = text
  }
  goal.oninput = () => {
    if (busy || !$('vibeStop').hidden) return
    masterStatus(goal.value.trim()
      ? (korean() ? 'Enter 또는 실행으로 시작 · Shift+Enter로 줄바꿈' : 'Press Enter or Run to start · Shift+Enter for a new line')
      : (korean() ? '작업을 입력하세요' : 'Enter a task'))
  }
  const progress = node('span', 'vsProgress')
  const label = node('span', '')
  const elapsed = node('span', '')
  label.setAttribute('role', 'status')
  elapsed.setAttribute('aria-hidden', 'true')
  progress.append(label, elapsed)
  master.append(progress)
  let submitting = false,
    clock,
    started
  function showProgress(mode = '', slots = []) {
    if (mode === 'nodes') {
      const ids = slots.slice(0, 2).join('·') + (slots.length > 2 ? '+' + (slots.length - 2) : '')
      const message = ids + (korean() ? ' AI 대기' : ' AI wait')
      if (label.textContent !== message) label.textContent = message
    }
    if (master.dataset.progress === mode) return
    if (mode && !master.dataset.progress) started = performance.now()
    master.dataset.progress = mode
    clearInterval(clock)
    progress.hidden = !mode
    if (mode !== 'nodes')
      label.textContent =
        {
          ai: korean() ? 'AI 작업 배분 중' : 'AI planning',
          ssh: korean() ? 'SSH 실행 중' : 'SSH running',
          approval: korean() ? '승인 대기 중' : 'Approval',
        }[mode] || ''
    if (!mode) return
    const tick = () => {
      elapsed.textContent =
        Math.floor((performance.now() - started) / 1000) + (korean() ? '초' : 's')
    }
    tick()
    clock = setInterval(tick, 1000)
  }
  showProgress()
  async function startBatch(request) {
    submitting = true
    showProgress('ai')
    try {
      const result = await api('vibe-start', request)
      if (!page.hidden) watchBatch(result.batch)
      return result
    } catch (e) {
      showProgress()
      throw e
    } finally {
      submitting = false
    }
  }
  run.onclick = submitGoal
  async function submitGoal() {
    const chosen = notice.value
    const targets = available().filter((t) => !chosen || t.id === chosen)
    const draft = goal.value.trim() || 'run'
    const numbered = /^\s*(?:node|노드)?\s*\d+(?:\s*[,，]\s*\d+)*\s*[:：]/im.test(draft)
    const text =
      chosen && targets.length && !numbered && !/^\/retry(?:\s|$)/.test(draft)
        ? String(targets[0].slot).padStart(2, '0') + ': ' + draft
        : draft
    if (busy || !$('vibeStop').hidden) return
    if (!targets.length) {
      masterStatus(korean() ? 'SSH 노드를 연결하고 로그인하세요' : 'Connect and sign in to an SSH node first')
      return
    }
    masterStatus(korean() ? '작업 전송 중…' : 'Submitting task…')
    busy = true
    run.disabled = notice.disabled = true
    try {
      const { selected } = await startBatch({ goal: text, targets })
      masterStatus(korean() ? '작업 접수됨' : 'Task accepted')
      selected.forEach((id, i) => effects.start(cards.get(id), 260 + (i % 8) * 90))
      if (draft === (goal.value.trim() || 'run')) {
        goal.value = ''
        frameNode()
      }
      await poll()
    } catch (e) {
      masterStatus(e.message)
      warn(e)
    } finally {
      busy = false
      updateMaster()
    }
  }
  // A short, visual-only launch cue. No terminal data is read or sent here.
  function launch(t, index) {
    const card = cards.get(t.id)
    if (!card || inline === card || reduced.matches) return
    pulse(t, true)
    effects.start(card, index * 90)
    card.rain?.remove()
    const canvas = node('canvas', 'vsRain')
    canvas.setAttribute('aria-hidden', 'true')
    canvas.width = 480
    canvas.height = 384
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    card.rain = canvas
    card.button.append(canvas)
    ctx.scale(2, 2)
    const start = performance.now() + index * 90
    const symbols = '01ABCDEF<>[]{}:+=_アカタナシツモヌクソ'
    const streams = Array.from({ length: 26 }, () => ({
      speed: 95 + Math.random() * 140,
      offset: Math.random() * 260,
    }))
    let last = -100
    function tick(now) {
      const age = now - start
      if (!canvas.isConnected || age > 2450 || reduced.matches || t.prompt || !t.ws) {
        canvas.remove()
        return
      }
      requestAnimationFrame(tick)
      if (age < 0 || age - last < 40) return
      last = age
      canvas.style.opacity = String(Math.min(1, age / 160, (2450 - age) / 460))
      ctx.fillStyle = '#020e0b'
      ctx.fillRect(0, 0, 240, 192)
      ctx.font = 'bold 10px monospace'
      streams.forEach(({ offset, speed }, col) => {
        const y = ((age * speed) / 1000 + offset) % 320
        for (let j = 0; j < 13; j++) {
          const line = y - 11 * j
          if (line < 0 || line > 204) continue
          ctx.fillStyle = j === 0 ? '#dbffeb' : 'rgba(28,255,137,' + (1 - j / 13) * 0.75 + ')'
          ctx.fillText(
            symbols[(col * 31 + j * 11 + Math.floor(age / 130)) % symbols.length],
            col * 9.4,
            line,
          )
        }
      })
      ctx.fillStyle = 'rgba(2,14,10,.88)'
      ctx.fillRect(0, 69, 240, 54)
      ctx.textAlign = 'center'
      ctx.fillStyle = '#60ffac'
      ctx.font = 'bold 10px monospace'
      ctx.fillText('RUST   /   0' + (index + 1), 120, 87)
      ctx.font = 'bold 16px monospace'
      ctx.fillStyle = '#ecfff4'
      ctx.fillText(['MPSC', 'QUICKSORT', 'SLIDING WINDOW', 'BINARY TREE'][index], 120, 109)
      ctx.textAlign = 'left'
      ctx.fillStyle = '#67ffab'
      ctx.fillRect(0, ((age % 950) / 950) * 192, 240, 0.8)
    }
    requestAnimationFrame(tick)
  }
  $('vibeHome').onclick = async () => {
    if (busy) return
    busy = true
    release()
    const nodes = visibleTabs().filter((t) => !t.admin)
    try {
      nodes.forEach(autoConnect)
      const results = await Promise.all(
        nodes.map(async (t) => {
          const c = cards.get(t.id)
          if (!c) return false
          try {
            await ensureConnected([t], () => !page.hidden && cards.get(t.id) === c)
            if (!(await defaultFolder(t))) return false
            c.t.manualBatch = c.batch
            c.preview = null
            c.task = null
            c.screen.classList.remove('vsReplay')
            effects.stop(c)
            showSurface(c)
            return true
          } catch {
            return false
          }
        }),
      )
      const count = results.filter(Boolean).length
      const failed = nodes.filter((_, i) => !results[i]).map((t) => visibleTabs().indexOf(t) + 1)
      warn(
        Error(
          (korean() ? '기본 폴더 확인 ' : 'Default folders verified ') +
            count +
            '/' +
            nodes.length +
            (failed.length
              ? (korean() ? ' · 확인 필요 ' : ' · Check nodes ') + failed.join(', ')
              : ''),
        ),
      )
    } finally {
      busy = false
      updateMaster()
    }
  }
  $('vibeQuick').onclick = async () => {
    if (busy) return
    const nodes = visibleTabs()
    const group = nodes.slice(0, 4)
    if (group.some((t) => t.admin))
      return warn(Error('Quick Start requires standard SSH nodes 1–4.'))
    const goal =
      'Node 1: MPSC\nNode 2: Quicksort\nNode 3: Sliding window\nNode 4: Binary tree insertion and inversion\nAll in Rust. Write and run tests.'
    busy = true
    $('vibeQuick').disabled = true
    try {
      const current = () => {
        const now = visibleTabs()
        return !page.hidden && nodes.length === now.length && nodes.every((t, i) => now[i] === t)
      }
      await ensureConnected(
        nodes.filter((t) => !t.admin),
        current,
      )
      if (group.length !== 4)
        throw Error('Quick Start needs four SSH sessions. Use Test 2×2 for one server.')
      if (!current()) return
      await startBatch({ goal, quick: true, targets: group.map((t) => ({ id: t.id })) })
      group.forEach(launch)
      await poll()
    } catch (e) {
      warn(e)
    } finally {
      busy = false
      $('vibeQuick').disabled = !$('vibeStop').hidden
    }
  }
  const clearMaster = $('vibeMasterClear')
  clearMaster.textContent = 'CLEAR'
  clearMaster.title = korean() ? '마스터 기록 지우기' : 'Clear Master history'
  clearMaster.onclick = () => clearHistory('master')
  $('vibeClear').onclick = () => clearHistory('all')
  function forgetOutput(t) {
    const c = cards.get(t.id)
    if (!c) return
    effects.stop(c)
    c.t.manualBatch = c.batch
    c.preview = c.last = null
    c.scrollback = ''
    c.rain?.remove()
    c.screen.replaceChildren()
    c.screen.classList.remove('vsReplay')
    showSurface(c)
  }
  async function clearHistory(scope, card) {
    if (busy || !$('vibeStop').hidden) return
    const number = card?.prompt.slice(0, 2)
    if (!(await confirmClear(scope, number)) || page.hidden || busy) return
    busy = true
    try {
      await api(
        scope === 'all' ? 'vibe-clear' : 'vibe-clear-' + scope,
        card ? { id: card.t.id } : {},
      )
      if (scope !== 'node') {
        history.replaceChildren()
        history.hidden = true
        goal.value = ''
      }
      if (scope !== 'master') {
        for (const t of card ? [card.t] : tabs.values()) {
          forgetOutput(t)
          if (!t.ws) t.term?.reset()
        }
      }
      await poll()
    } catch (e) {
      warn(e)
    } finally {
      busy = false
      updateMaster()
    }
  }
  function historyEntry(text, seq) {
    if (text.startsWith('❯ ')) {
      const entry = node('div', 'vsPrevious')
      const prompt = text.slice(2)
      async function revise(editing) {
        const request = { seq, version, latest, operation: editing ? 'rewind' : 'remove' }
        if (busy || !$('vibeStop').hidden)
          throw Error(korean() ? '작업 완료 후 수정하세요' : 'Wait for the current task to finish')
        if (!(await window.confirmContext(editing, 'master', prompt)) || !entry.isConnected) return
        await api('vibe-revise', request)
        if (editing) {
          goal.value = prompt
          goal.focus()
          goal.setSelectionRange(prompt.length, prompt.length)
        }
        await poll()
      }
      function action(cls, icon, title, fn) {
        const button = node('button', 'vsHistoryAction ' + cls, icon)
        button.title = title
        button.setAttribute('aria-label', title)
        button.onclick = (e) => {
          e.stopPropagation()
          fn(button).catch(warn)
        }
        entry.append(button)
      }
      action('vsPromptRemove', '×', korean() ? '삭제' : 'Remove', () => revise(false))
      action('vsRecall', '✎', korean() ? '수정' : 'Edit', () => revise(true))
      action('vsPromptCopy', '⧉', korean() ? '복사' : 'Copy', (button) =>
        window.copyContext(button, prompt),
      )
      entry.append(text)
      return entry
    }
    const result = /^(Complete|Failed|Stopped) · (\d+\/\d+) (verified|finished)$/.exec(text)
    const title = result && { Complete: '완료', Failed: '실패', Stopped: '중단됨' }[result[1]]
    return node(
      'div',
      '',
      korean() && result
        ? title + ' · ' + result[2] + (result[3] === 'finished' ? ' 완료' : ' 검증 완료')
        : text,
    )
  }
  $('vibeStop').onclick = () => api('vibe-stop').then(poll).catch(warn)
  // Jump to a worker without taking over its keyboard or interrupting replay.
  const phaseNames = {
    queued: '대기 중',
    waiting: '선행 노드 대기',
    blocked: '선행 노드 미완료',
    thinking: 'AI 응답 대기 중',
    idle: '대기',
    executing: '실행 중',
    reviewing: '검증 중',
    verified: '검증 완료',
    answered: '응답 완료',
    interrupted: '중단됨',
    failed: '실행 실패',
    'planning failed': '계획 실패',
  }
  const strip = $('workerStrip')
  const outcome = $('vibeStatus')
  const jump = node('button', 'vsJump')
  jump.hidden = true
  const retry = node('button', 'vsRetry')
  retry.hidden = true
  strip.before(jump, retry)
  const meter = node('div', 'vsMeter')
  meter.setAttribute('aria-hidden', 'true')
  meter.append(node('div', ''))
  outcome.parentElement.append(meter)
  function updateOutcome(data) {
    const rows = data.rows.filter((r) => r.state !== 'idle')
    const answered = rows.some((r) => r.state === 'answered')
    const done = rows.filter((r) => r.state === 'verified' || r.state === 'answered').length
    meter.hidden = !cards.size || !rows.length
    retry.hidden = true
    if (meter.hidden) delete outcome.dataset.result
    if (meter.hidden) {
      jump.hidden = true
      return
    }
    const ko = korean()
    const failed = rows.filter((r) => ['failed', 'planning failed'].includes(r.state))
    const stopped = rows.filter((r) => r.state === 'interrupted')
    const blocked = rows.filter((r) => r.state === 'blocked')
    const state = data.running
      ? 'running'
      : failed.length
        ? 'failed'
        : stopped.length
          ? 'stopped'
          : blocked.length
            ? 'blocked'
            : 'complete'
    const title = ko
      ? {
          running: '진행 중',
          failed: '실행 실패',
          stopped: '중단됨',
          blocked: '진행 불가',
          complete: '완료',
        }[state]
      : {
          running: 'Working',
          failed: 'Failed',
          stopped: 'Stopped',
          blocked: 'Blocked',
          complete: 'Complete',
        }[state]
    const summary = title + ' · ' + done + '/' + rows.length + (answered ? (ko ? ' 완료' : ' finished') : (ko ? ' 검증 완료' : ' verified'))
    if (!submitting && (data.running || !goal.value.trim())) {
      if (outcome.textContent !== summary) outcome.textContent = summary
      outcome.dataset.result = state
    }
    meter.firstChild.style.transform = 'scaleX(' + done / rows.length + ')'
    // Jump by terminal ID even if the visible grid has been reordered.
    const problem = [...failed, ...stopped].find((r) => cards.has(r.id))
    jump.hidden = !problem
    if (!problem) return
    const card = cards.get(problem.id)
    const number = card.button.querySelector('.vsNumber').textContent
    const text = (ko ? '노드 ' : 'Node ') + number + ' ↗'
    if (jump.textContent !== text) jump.textContent = text
    jump.title = ko ? phaseNames[problem.state] : problem.state
    jump.setAttribute('aria-label', text + ' · ' + jump.title)
    jump.onclick = () => frameNode(card.button)
    if (!data.running && !problem.integration && !problem.prerequisites?.length &&
        !rows.some(r => r.prerequisites?.includes(problem.slot)) &&
        ['failed', 'interrupted'].includes(problem.state) && available().some(t => t.id === problem.id)) {
      retry.hidden = false
      retry.textContent = ko ? '↻ 재시도' : '↻ Retry'
      retry.title = ko ? '이 노드의 재시도 명령 입력' : 'Prepare retry for this node'
      retry.onclick = () => {
        const target = available().find(t => t.id === problem.id)
        if (!target || busy || goal.value.trim()) return goal.focus()
        notice.value = target.id
        updateMaster()
        goal.value = '/retry ' + String(target.slot).padStart(2, '0')
        goal.focus({ preventScroll: true })
      }
    }
  }
  function updateStrip(rows) {
    const states = new Map(rows.filter((r) => r.state !== 'idle').map((r) => [r.id, r.state]))
    let index = 0,
      slot = 0
    for (const [id, card] of cards) {
      slot++
      const state = states.get(id)
      if (!state) continue
      let chip = strip.children[index++]
      if (!chip) {
        chip = node('button', 'workerChip')
        strip.append(chip)
        if (states.size <= 8) window.slideIn?.(chip)
      }
      const number = String(slot).padStart(2, '0')
      if (chip.textContent !== number) chip.textContent = number
      if (chip.dataset.phase !== state) chip.dataset.phase = state
      const label =
        (korean() ? '노드 ' : 'Node ') +
        number +
        ' · ' +
        (korean() ? phaseNames[state] || state : state)
      if (chip.title !== label) {
        chip.title = label
        chip.setAttribute('aria-label', label)
      }
      chip.onclick = () => frameNode(framed === card.button ? null : card.button)
    }
    while (strip.children.length > index) strip.lastChild.remove()
    strip.hidden = !index
  }
  let feedBatch, stopFeed
  const nodeReplies = new Map()
  function drawReply(card, fresh = false) {
    const item = nodeReplies.get(card.t.id)
    if (!item || (!fresh && card.button.dataset.phase !== 'thinking')) return
    const caption = window.aiCaption(item)
    if (caption) card.activity.textContent = caption + (item.text ? ' · ' + item.text.slice(-160) : '')
  }
  function watchBatch(batch) {
    if (batch === feedBatch) return
    stopFeed?.()
    nodeReplies.clear()
    feedBatch = batch
    if (!batch || !window.watchAI) return
    stopFeed = window.watchAI({ batch }, (nodes) => {
      if (page.hidden || batch !== feedBatch) return
      for (const [id, item] of Object.entries(nodes)) {
        if (id === 'master' && master.dataset.progress === 'ai' && item.chars)
          label.textContent = window.aiCaption(item)
        const card = cards.get(id)
        if (card) {
          nodeReplies.set(id, item)
          drawReply(card, true)
        }
      }
    })
  }
  async function poll() {
    clearTimeout(frame)
    const ticket = ++epoch
    if (page.hidden) return
    try {
      const data = await api('vibe-status', { since: history.childElementCount, version })
      if (page.hidden || ticket !== epoch) return
      if (!submitting) {
        const active = data.running && !data.approval ? data.rows : []
        const waiting = new Set(active.filter((r) => r.state === 'thinking').map((r) => r.id))
        const slots = []
        for (const [id, c] of cards) {
          const pending = waiting.has(id)
          c.button.classList.toggle('vsWaiting', pending)
          if (pending) slots.push(c.button.querySelector('.vsNumber').textContent)
        }
        const planning = active.some((r) => r.state === 'queued')
        showProgress(
          data.approval
            ? 'approval'
            : slots.length
              ? 'nodes'
              : planning
                ? 'ai'
                : data.running
                  ? 'ssh'
                  : '',
          slots,
        )
      }
      const approval = data.approval
      const prompt = approval
        ? {
            id: approval.id,
            question: approval.command,
            choices: korean() ? ['거절', '이번만 허용'] : ['Decline', 'Allow once'],
          }
        : data.question
      const box = $('vibeQuestion')
      box.classList.toggle('approvalRequired', Boolean(approval))
      window.showAgentChoice(box, prompt, (answer) =>
        approval
          ? api('vibe-approve', { batch: data.batch, approval: approval.id, allow: answer.choice === 1 })
          : api('vibe-answer', { batch: data.batch, ...answer }),
      )
      if (data.version !== version) {
        const initial = version === null
        version = data.version
        history.replaceChildren()
        history.hidden = true
        if (!initial && !data.batch) {
          for (const t of tabs.values()) forgetOutput(t)
        }
        if (!initial && !goal.value.trim() && !submitting) masterStatus(korean() ? '기록을 지웠습니다' : 'History cleared')
      }
      window.shellMeter?.(data.usage,data.batch)
      const usage = $('vibeUsage')
      const tally = data.usage?.reported
      const attempts = data.usage?.attempts || 0
      usage.hidden = !attempts || !!data.usage?.sources
      if (attempts && tally) {
        const pending = tally.calls < attempts
        const tokens = tally.tokens.toLocaleString() + (pending || tally.partial ? '+' : '')
        const cost = tally.cost ? tally.cost.split(' · ')[0] + (pending || tally.partialCost ? '+' : '') : '—'
        usage.textContent = tokens + (korean() ? ' 토큰 · ' : ' tokens · ') + cost
        usage.title = [attempts + (korean() ? '회 요청' : ' requests'), tally.cost].filter(Boolean).join(' · ')
      } else {
        usage.textContent = usage.title = ''
      }
      updateStrip(data.rows)
      $('vibeClear').disabled = busy || data.running
      clearMaster.disabled = busy || data.running
      clearMaster.hidden = !history.childElementCount && !data.history?.length
      for (const card of cards.values()) {
        card.erase.disabled = busy || data.running
        card.clear.hidden = busy || data.running
      }
      const configured = $('status').dataset.aiMode
      const mode = data.mode || configured
      const inference =
        data.running && data.rows.some((row) => ['queued', 'thinking'].includes(row.state))
      showMode(mode, inference && !data.approval, data.advising)
      if (data.history?.length) {
        const follow = history.scrollHeight - history.clientHeight - history.scrollTop < 10
        history.hidden = false
        for (const [i, text] of data.history.entries()) {
          const entry = historyEntry(text, data.sequences[i])
          entry.dataset.text = text
          history.append(entry)
        }
        if (follow) history.scrollTop = history.scrollHeight
      }
      latest = data.latest
      history.dataset.loading = String(data.history?.length === 100)
      watchBatch(data.running ? data.batch : null)
      $('vibeStop').hidden = !data.running
      $('vibeQuick').disabled = busy || data.running
      updateOutcome(data)
      for (const c of cards.values()) {
        if (c.batch !== data.batch) {
          c.stop.hidden = true
          c.scrollback = ''
          c.task = null
          delete c.button.dataset.phase
          c.preview = null
          c.last = null
          c.seq = null
          c.batch = data.batch
          c.screen.classList.remove('vsReplay')
          if (!data.rows.some((row) => row.id === c.t.id)) {
            effects.stop(c)
            c.rain?.remove()
          }
          showSurface(c)
          c.activity.textContent = c.t.cwd || 'Manual SSH'
          c.button.title = guid(c.t.id)
        }
      }
      const phases = new Map(data.rows.map((row) => [row.slot, row.state]))
      for (const row of data.rows) {
        const c = cards.get(row.id)
        if (!c) continue
        c.stop.hidden =
          !data.running ||
          !['queued', 'waiting', 'thinking', 'executing', 'reviewing'].includes(row.state)
        if (row.preview?.assignment) {
          c.button.title = guid(row.id) + ' · ' + row.preview.assignment
          c.task = row.preview.assignment.split('.')[0]
        }
        if (
          c.t.manualBatch === data.batch ||
          ['interrupted', 'failed', 'blocked', 'planning failed'].includes(row.state)
        ) {
          c.rain?.remove()
          c.preview = null
          c.last = null
          c.screen.classList.remove('vsReplay')
          showSurface(c)
        } else replay(c, row.preview)
        if (
          row.state === 'verified' &&
          c.preview &&
          (c.preview.exit == null || !c.preview.source || c.finished === data.batch)
        ) {
          c.t.manualBatch = data.batch
          c.preview = null
          c.last = null
          c.screen.classList.remove('vsReplay')
          showSurface(c)
        }
        if (row.seq !== c.seq) {
          c.seq = row.seq
          c.activity.textContent =
            (row.state === 'verified' ? '✓ ' : '') +
            (row.state === 'thinking'
              ? korean()
                ? 'AI 응답 대기 중'
                : 'Waiting for AI'
              : korean()
                ? phaseNames[row.state] || row.state
                : row.state) +
            ' · ' +
            (row.integration ? (korean() ? '통합 검증' : 'Integration') : c.task || row.step)
          c.button.dataset.phase = row.state
          drawReply(c)
        }
        // A parent can finish without changing this worker's sequence number.
        if (row.state === 'waiting' || row.state === 'blocked') {
          const parents = row.prerequisites
            .filter((n) =>
              row.state === 'waiting'
                ? phases.get(n) !== 'verified'
                : ['failed', 'blocked', 'interrupted'].includes(phases.get(n)),
            )
            .map((n) => String(n).padStart(2, '0'))
            .join(', ')
          const label = row.state === 'waiting' ? 'Waiting on' : 'Blocked by'
          const text = (korean() ? phaseNames[row.state] : label) + (parents ? ' · ' + parents : '')
          if (c.activity.textContent !== text) c.activity.textContent = text
        }
      }
    } catch (e) {
      if (ticket !== epoch) return
      if (!submitting) {
        showProgress()
        for (const c of cards.values()) c.button.classList.remove('vsWaiting')
      }
      $('vibeStatus').textContent = e.message
    }
    if (!page.hidden && ticket === epoch)
      frame = setTimeout(poll, $('vibeStop').hidden ? 1500 : 250)
  }
  return {
    show,
    hide,
    pulse,
    forgetOutput,
    visible: () => !page.hidden,
    number: (t) => visibleTabs().indexOf(t) + 1,
    refresh,
    restore,
    focus(t) {
      selected = t
      focusId = t.id
      save()
    },
    back(t) {
      focusId = null
      show(t)
    },
    reset() {
      clearTimeout(saveTimer)
      saveTimer = null
      history.replaceChildren()
      history.hidden = true
      version = null
      generation++
      focusId = restored = null
      order = []
      grid.restore()
      hide()
      group = null
      camera = null
      vertical = false
      goal.value = ''
    },
  }
}
