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
export function vibeShell(tabs, select) {
  const view = $('vibeView'),
    page = $('vibe'),
    world = node('div', 'vsWorld')
  view.append(world)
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
    points = new Map(),
    allowed = new Map()
  function draw() {
    matrix.identity().scale(scale, scale).translate(pan.x, pan.y)
    const m = matrix.elements
    world.style.transform = 'matrix(' + [m[0], m[1], m[3], m[4], m[6], m[7]].join(',') + ')'
    $('vibeScale').textContent = Math.round(scale * 100) + '%'
    view.style.backgroundPosition = pan.x + 'px ' + pan.y + 'px'
  }
  function fit() {
    scale = Math.min(1.8, (view.clientWidth - 32) / width, (view.clientHeight - 32) / height)
    pan.set((view.clientWidth - width * scale) / 2, (view.clientHeight - height * scale) / 2)
    draw()
  }
  function zoom(f, x = view.clientWidth / 2, y = view.clientHeight / 2) {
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
  $('vibeFit').onclick = fit
  view.onwheel = (e) => {
    e.preventDefault()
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
    points.set(e.pointerId, pos(e))
    e.target.setPointerCapture(e.pointerId)
  }
  view.onpointermove = (e) => {
    if (!points.has(e.pointerId)) return
    const [a, d] = gesture()
    points.set(e.pointerId, pos(e))
    const [b, l] = gesture()
    if (d || b.distanceTo(a) > 2) dragged = true
    pan.add(b.clone().sub(a))
    if (d) zoom(l / d, b.x, b.y)
    else draw()
  }
  view.onpointerup = view.onpointercancel = (e) => points.delete(e.pointerId)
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
  // Animate a copy of accepted operations. Never feed animation frames into xterm or SSH.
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
        '$ ' +
        prev.command +
        '\n' +
        prev.output +
        '\nexit ' +
        prev.exit +
        '\n'
      ).slice(-1800)
    }
    card.preview = record
    const parts =
      typeof Intl.Segmenter === 'function'
        ? Array.from(
            new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(record.command),
            (v) => v.segment,
          )
        : Array.from(record.command)
    const start = performance.now()
    let shown = 0
    function advance(now) {
      if (!card.button.isConnected || card.preview?.step !== record.step || card.t.prompt) return
      const item = card.preview
      const speed = Math.min(54, 2200 / Math.max(parts.length, 1))
      const n = reduced.matches
        ? parts.length
        : Math.min(parts.length, Math.floor((now - start) / speed) + 1)
      if (n !== shown || card.exit !== item.exit) {
        shown = n
        card.exit = item.exit
        card.last = null
        card.screen.classList.add('vsReplay')
        card.screen.style.fontSize = '12px'
        card.screen.replaceChildren(
          node('span', 'vsResult', card.scrollback || ''),
          document.createTextNode('$ ' + parts.slice(0, n).join('')),
        )
        if (n === parts.length && item.exit != null) {
          card.screen.append(node('span', 'vsResult', '\n' + item.output + '\nexit ' + item.exit))
          pulse(card.t, false)
        } else card.screen.append(node('i', 'vsCaret', '▏'))
        card.screen.scrollTop = card.screen.scrollHeight
      }
      if (n < parts.length || item.exit == null) {
        if (now - start < 125000) requestAnimationFrame(advance)
      }
    }
    pulse(card.t, true)
    requestAnimationFrame(advance)
  }
  function paint(card) {
    const { t, screen, status, button } = card,
      term = t.term
    const state = t.prompt
      ? 'Auth'
      : t.ws?.readyState === 1
        ? 'Live'
        : t.ws
          ? 'Connecting'
          : 'Offline'
    status.textContent = state
    button.dataset.state = state
    const b = term?.buffer.active
    if (card.preview && !t.prompt && t.ws) return
    if (!b || t.prompt) {
      card.last = null
      screen.textContent = t.prompt ? 'Authentication required' : 'Select to connect'
      return
    }
    const rows = []
    for (let i = 0; i < term.rows; i++)
      rows.push(
        (b.getLine(b.viewportY + i)?.translateToString(true) || '').replace(
          /SC-SUDO-[0-9a-f]{32}:/g,
          '',
        ),
      )
    const cy = b.baseY + b.cursorY - b.viewportY
    while (rows.length > cy + 1 && rows.at(-1) === '') rows.pop()
    const cols = Math.max(
      b.cursorX + 1,
      ...rows.map((line) => line.replace(/[^\x00-\x7f]/g, '  ').length),
    )
    screen.style.fontSize = Math.min(14, 238 / (cols * 0.615), 200 / (rows.length * 1.2)) + 'px'
    const text = rows.join('\n')
    const key = state + '|' + text + '|' + cy + '|' + b.cursorX
    if (card.last !== key) {
      card.last = key
      screen.textContent = text
      if (cy >= 0 && cy < term.rows && t.ws) {
        const cursor = node('i', 'vsCursor')
        cursor.style.left = b.cursorX + 'ch'
        cursor.style.top = cy * 1.2 + 'em'
        screen.append(cursor)
      }
    }
  }
  function layout() {
    cards.clear()
    world.replaceChildren()
    const list = [...tabs.values()],
      count = list.length
    const columns = Math.min(8, Math.max(1, Math.ceil(Math.sqrt(count))))
    const rows = Math.max(1, Math.ceil(count / columns))
    width = columns * 308 - 44
    height = rows * 308 - 44 + 90
    const master = node('button', 'vsMaster', '⚡ MASTER  ›  Give a goal')
    master.style.left = width / 2 - 119 + 'px'
    master.onclick = (e) => {
      if (!dragged || !e.detail) configure()
    }
    world.append(master)
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    svg.setAttribute('width', width)
    svg.setAttribute('height', height)
    world.prepend(svg)
    list.forEach((t, i) => {
      const x = (i % columns) * 308,
        y = 90 + Math.floor(i / columns) * 308
      let len = 5
      while (len < 32 && list.some((o) => o !== t && o.id.slice(0, len) === t.id.slice(0, len)))
        len++
      const button = node('button', 'vsNode'),
        head = node('span', 'vsHead'),
        status = node('small', ''),
        screen = node('pre', 'vsScreen')
      button.dataset.id = t.id
      button.style.left = x + 'px'
      button.style.top = y + 'px'
      button.title = guid(t.id)
      button.classList.toggle('vsSelected', t === selected)
      head.append(
        node('strong', '', (t.admin ? 'sudo · ' : '') + (t.label || t.host)),
        node('span', '', t.id.slice(0, len)),
        status,
      )
      const activity = node('span', 'vsActivity', t.cwd || 'Manual SSH')
      button.append(head, screen, activity)
      button.onclick = (e) => {
        if (!dragged || !e.detail) {
          hide()
          select(t)
        }
      }
      world.append(button)
      const side = x + (x + 132 < width / 2 ? 286 : -22),
        lane = 62 + (i % 6) * 3
      const path =
        'M ' +
        width / 2 +
        ' 42 V ' +
        lane +
        ' H ' +
        (y === 90 ? x + 132 : side) +
        ' V ' +
        (y === 90 ? y : y + 130) +
        (y === 90 ? '' : ' H ' + (side < x ? x : x + 264))
      const wire = document.createElementNS(svg.namespaceURI, 'path')
      wire.setAttribute('d', path)
      svg.append(wire)
      const stop = node('button', 'vsAbort', '■ Stop')
      stop.hidden = true
      stop.style.left = x + 190 + 'px'
      stop.style.top = y + 224 + 'px'
      stop.setAttribute('aria-label', 'Stop worker ' + t.id.slice(0, len))
      stop.onclick = () => api('vibe-stop', { id: t.id }).then(poll).catch(warn)
      world.append(stop)
      const card = { t, button, screen, status, activity, path, stop }
      cards.set(t.id, card)
      paint(card)
    })
    $('vibeCount').textContent = count + ' / 64'
    $('vibeAdd').disabled = count >= 64
    $('vibeStatus').textContent = count
      ? 'Select a terminal to type · Drag to pan'
      : 'Add an SSH connection to begin'
    fit()
  }
  function refresh() {
    if (page.hidden) return
    if (cards.size !== tabs.size || [...tabs.keys()].some((id) => !cards.has(id))) layout()
    for (const c of cards.values()) paint(c)
  }
  function show(t) {
    selected = t
    page.hidden = false
    layout()
    if (camera && camera.width === width && camera.height === height) {
      scale = camera.scale
      pan.copy(camera.pan)
      draw()
    }
    view.focus()
    clearInterval(timer)
    timer = setInterval(refresh, 300)
    poll()
  }
  function hide() {
    if (!page.hidden) camera = { width, height, scale, pan: pan.clone() }
    epoch++
    page.hidden = true
    clearInterval(timer)
    clearTimeout(frame)
    points.clear()
    cards.clear()
    world.replaceChildren()
    $('vibeSheet').close()
  }
  new ResizeObserver(() => {
    if (!page.hidden) fit()
  }).observe(view)
  $('vibeExit').onclick = () => $('shell').click()
  $('vibeAdd').onclick = () => $('addHost').click()
  document.addEventListener('keydown', (e) => {
    if (!page.hidden && e.key === 'Escape' && !document.querySelector('dialog[open]')) {
      e.preventDefault()
      $('vibeExit').click()
    }
  })
  function configure() {
    const box = $('vibeTargets')
    box.replaceChildren()
    for (const t of tabs.values()) {
      if (t.admin || t.prompt || t.ws?.readyState !== 1) continue
      const label = node('label', 'vsTarget'),
        check = node('input', ''),
        path = node('input', '')
      check.type = 'checkbox'
      check.checked = allowed.has(t.id)
      path.value = allowed.get(t.id) || t.cwd || ''
      path.placeholder = '/absolute/project'
      path.setAttribute('aria-label', 'Approved project for ' + t.host)
      label.append(check, node('span', '', t.user + '@' + t.host + ' · ' + t.id.slice(0, 6)), path)
      label.dataset.id = t.id
      box.append(label)
    }
    $('vibeNotice').textContent = box.children.length
      ? 'Only checked projects are authorized.'
      : 'Connect a standard SSH session first.'
    $('vibeSheet').showModal()
    $('vibeGoal').focus()
  }
  $('vibeCancel').onclick = () => $('vibeSheet').close()
  $('vibeRun').onclick = async () => {
    if (busy) return
    const targets = []
    for (const row of $('vibeTargets').children)
      if (row.firstChild.checked) targets.push({ id: row.dataset.id, cwd: row.lastChild.value })
    busy = true
    $('vibeRun').disabled = true
    try {
      await api('vibe-start', { goal: $('vibeGoal').value, targets })
      allowed.clear()
      targets.forEach((t) => allowed.set(t.id, t.cwd))
      $('vibeGoal').value = ''
      $('vibeSheet').close()
      poll()
    } catch (e) {
      $('vibeNotice').textContent = e.message
    } finally {
      busy = false
      $('vibeRun').disabled = false
    }
  }
  $('vibeStop').onclick = () => api('vibe-stop').then(poll).catch(warn)
  async function poll() {
    clearTimeout(frame)
    const ticket = ++epoch
    if (page.hidden) return
    try {
      const data = await api('vibe-status')
      if (page.hidden || ticket !== epoch) return
      $('vibeStop').hidden = !data.running
      if (data.rows.length) $('vibeStatus').textContent = data.summary
      for (const c of cards.values()) {
        if (c.batch !== data.batch) {
          c.stop.hidden = true
          c.scrollback = ''
          delete c.button.dataset.phase
          c.preview = null
          c.last = null
          c.seq = null
          c.batch = data.batch
          c.screen.classList.remove('vsReplay')
          c.activity.textContent = c.t.cwd || 'Manual SSH'
          c.button.title = guid(c.t.id)
        }
      }
      for (const row of data.rows) {
        const c = cards.get(row.id)
        if (!c) continue
        c.stop.hidden =
          !data.running || !['queued', 'thinking', 'executing', 'reviewing'].includes(row.state)
        if (row.preview?.assignment) c.button.title = guid(row.id) + ' · ' + row.preview.assignment
        if (['interrupted', 'review required'].includes(row.state)) {
          c.preview = null
          c.last = null
          c.seq = null
          c.batch = data.batch
          c.screen.classList.remove('vsReplay')
        } else replay(c, row.preview)
        if (row.state === 'verified' && c.preview && c.preview.exit == null) {
          c.preview = null
          c.last = null
          c.screen.classList.remove('vsReplay')
        }
        if (row.seq !== c.seq) {
          c.seq = row.seq
          c.activity.textContent =
            row.state + ' · ' + row.step + (row.preview?.phase ? ' · ' + row.preview.phase : '')
          c.button.dataset.phase = row.state
        }
      }
    } catch (e) {
      $('vibeStatus').textContent = e.message
    }
    if (!page.hidden && ticket === epoch)
      frame = setTimeout(poll, $('vibeStop').hidden ? 1500 : 250)
  }
  return {
    show,
    hide,
    pulse,
    visible: () => !page.hidden,
    reset() {
      hide()
      camera = null
      allowed.clear()
      $('vibeTargets').replaceChildren()
      $('vibeGoal').value = ''
    },
  }
}
