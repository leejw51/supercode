// Keep terminal identity and keyboard routing independent of display coordinates.
export function gridLayout(master, cards, save) {
  let positions = new Map(),
    drag,
    motion
  function place(card, x, y) {
    for (const [el, dx, dy] of card.parts) {
      el.style.left = x + dx + 'px'
      el.style.top = y + dy + 'px'
    }
  }
  function wire(card) {
    let path = card.originalPath
    if (motion || drag?.moved || positions.has('master') || positions.has(card.t.id)) {
      const x = parseFloat(master.style.left) + 132,
        y = parseFloat(master.style.top) + 132
      const dx = parseFloat(card.button.style.left) + 132 - x,
        dy = parseFloat(card.button.style.top) + 132 - y
      path =
        Math.abs(dx) > Math.abs(dy)
          ? `M${x} ${y} c${dx / 2} 0 ${dx / 2} ${dy} ${dx} ${dy}`
          : `M${x} ${y} c0 ${dy / 2} ${dx} ${dy / 2} ${dx} ${dy}`
    }
    card.path = path
    card.wire.setAttribute('d', path)
  }
  const root = { button: master, parts: [[master, 0, 0]] }
  function move(id, xy) {
    const card = id === 'master' ? root : cards.get(id)
    if (!card) return
    place(card, ...xy)
    if (card === root) cards.forEach(wire)
    else wire(card)
  }
  function stopMotion() {
    if (!motion) return
    const { frame, tracks } = motion
    motion = null
    cancelAnimationFrame(frame)
    for (const { card, x, y } of tracks) place(card, x, y)
    cards.forEach(wire)
    master.parentElement?.classList.remove('vsArranging')
  }
  function capture() {
    const items = new Map([['master', master.getBoundingClientRect()]])
    for (const [id, card] of cards) items.set(id, card.button.getBoundingClientRect())
    stopMotion()
    return items
  }
  function animateFrom(before) {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const world = master.parentElement
    const box = world.getBoundingClientRect()
    const zoom = new DOMMatrix(getComputedStyle(world).transform).a
    const tracks = []
    for (const [id, rect] of before) {
      const card = id === 'master' ? root : cards.get(id)
      if (!card) continue
      const x = card.button.offsetLeft,
        y = card.button.offsetTop
      const dx = (rect.left + rect.width / 2 - box.left) / zoom - x - 132
      const dy = (rect.top + rect.height / 2 - box.top) / zoom - y - 132
      tracks.push({ card, x, y, dx, dy, delay: Math.min(120, tracks.length * 22) })
    }
    motion = { tracks }
    world.classList.add('vsArranging')
    const start = performance.now()
    function tick(now) {
      const elapsed = now - start
      if (elapsed >= 850) return stopMotion()
      for (const track of tracks) {
        const { card, x, y, dx, dy, delay } = track
        const ms = elapsed - delay
        const t = Math.max(0, Math.min(1, ms / 460))
        const ease =
          t === 0 || t === 1 ? t : t < 0.5 ? 2 ** (20 * t - 10) / 2 : 1 - 2 ** (-20 * t + 10) / 2
        // Cap the overshoot in world units, even on a very large board.
        const u = Math.max(0, ms - 340) / 1000
        const spring =
          Math.min(0.05, 10 / Math.max(1, Math.hypot(dx, dy))) *
          Math.sin(32 * u) *
          Math.exp(-12 * u)
        place(card, x + dx * (1 - ease - spring), y + dy * (1 - ease - spring))
        if (ms >= 370 && !track.landed) {
          track.landed = true
          const color = card.button.style.getPropertyValue('--beam') || '#67ffd3'
          card.button.animate(
            [
              { boxShadow: '0 0 0 0 transparent' },
              { boxShadow: '0 0 18px 2px ' + color, offset: 0.24 },
              { boxShadow: '0 0 0 12px transparent' },
            ],
            { duration: 340, easing: 'ease-out' },
          )
        }
      }
      cards.forEach(wire)
      motion.frame = requestAnimationFrame(tick)
    }
    tick(start)
  }
  return {
    capture,
    animateFrom,
    stopMotion,
    restore(data) {
      positions = new Map(Object.entries(data || {}))
    },
    snapshot(ids) {
      return Object.fromEntries(
        [...positions].filter(([id]) => id === 'master' || ids.includes(id)),
      )
    },
    apply() {
      positions.forEach((xy, id) => move(id, xy))
    },
    arrange() {
      positions.delete('master')
      for (const id of cards.keys()) positions.delete(id)
    },
    bounds() {
      const all = [master, ...Array.from(cards.values(), (c) => c.button)]
      return [
        Math.min(...all.map((el) => el.offsetLeft)),
        Math.min(...all.map((el) => el.offsetTop)),
        Math.max(...all.map((el) => el.offsetLeft + 264)),
        Math.max(...all.map((el) => el.offsetTop + 288)),
      ]
    },
    begin(e, scale) {
      stopMotion()
      if (drag) return true
      if (e.button !== 0 || !e.target.closest('.vsHead, #vibeMasterZoom')) return false
      const el = e.target.closest('.vsNode, .vsMaster')
      drag = {
        id: el.dataset.id || 'master',
        el,
        pointer: e.pointerId,
        scale,
        x: e.clientX,
        y: e.clientY,
        left: el.offsetLeft,
        top: el.offsetTop,
      }
      e.target.setPointerCapture(e.pointerId)
      return true
    },
    track(e) {
      if (!drag || drag.pointer !== e.pointerId) return false
      const dx = e.clientX - drag.x,
        dy = e.clientY - drag.y
      if (!drag.moved && Math.hypot(dx, dy) < 5) return false
      drag.moved = true
      drag.el.classList.add('vsMoving')
      const clamp = (n) => Math.round(Math.max(-30000, Math.min(30000, n)))
      move(drag.id, [clamp(drag.left + dx / drag.scale), clamp(drag.top + dy / drag.scale)])
      return true
    },
    end(e) {
      if (!drag || (e && drag.pointer !== e.pointerId)) return
      const { el, moved, id, left, top } = drag
      drag = null
      el.classList.remove('vsMoving')
      if (!moved) return
      if (e?.type === 'pointerup') {
        positions.set(id, [el.offsetLeft, el.offsetTop])
        save()
      } else place({ parts: id === 'master' ? root.parts : cards.get(id).parts }, left, top)
      cards.forEach(wire)
    },
    get custom() {
      return positions.has('master') || [...cards.keys()].some((id) => positions.has(id))
    },
  }
}
