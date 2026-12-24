import { animate } from 'motion'
import { Vector2 } from 'three/src/math/Vector2.js'
import { damp } from 'three/src/math/MathUtils.js'

// A single transparent surface keeps particle count independent of the zoom level.
const expo = (t) =>
  t === 0 || t === 1 ? t : t < 0.5 ? 2 ** (20 * t - 10) / 2 : 1 - 2 ** (-20 * t + 10) / 2
export function dispatchEffects(view, world, reduced) {
  const canvas = document.createElement('canvas')
  canvas.className = 'vsEffects'
  canvas.setAttribute('aria-hidden', 'true')
  view.append(canvas)
  const ctx = canvas.getContext('2d')
  const tracks = new Map()
  let frame = 0,
    last = 0
  function stop(card) {
    const fx = tracks.get(card)
    if (!fx) return
    fx.motion?.stop()
    tracks.delete(card)
  }
  function start(card, delay = 0, flight = true) {
    if (!ctx || !card || reduced.matches || card.button.classList.contains('vsTyping')) return
    stop(card)
    const route = document.createElementNS('http://www.w3.org/2000/svg', 'path')
    route.setAttribute('d', card.path)
    const length = route.getTotalLength()
    const fx = {
      route,
      length,
      progress: flight ? 0 : 1,
      deadline: performance.now() + delay + 2400,
      color: card.button.style.getPropertyValue('--beam'),
      pos: null,
      particles: [],
      trail: [],
      delay: performance.now() + delay,
      flight,
    }
    tracks.set(card, fx)
    if (flight)
      fx.motion = animate(0, 1, {
        duration: 1.35,
        delay: delay / 1000,
        ease: expo,
        onUpdate: (v) => (fx.progress = v),
      })
    if (!frame) {
      last = performance.now()
      frame = requestAnimationFrame(render)
    }
  }
  function follow(card) {
    if (!tracks.has(card)) start(card, 0, false)
    const fx = tracks.get(card)
    if (fx) fx.deadline = performance.now() + 700
  }
  function render(now) {
    frame = 0
    const dt = Math.max(0.001, Math.min(0.05, (now - last) / 1000))
    last = now
    const dpr = Math.min(2, window.devicePixelRatio || 1),
      w = view.clientWidth,
      h = view.clientHeight
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr)
      canvas.height = Math.round(h * dpr)
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.clearRect(0, 0, w, h)
    const box = view.getBoundingClientRect(),
      origin = world.getBoundingClientRect()
    const z = new DOMMatrix(getComputedStyle(world).transform).a
    ctx.globalCompositeOperation = 'lighter'
    for (const [card, f] of tracks) {
      if (
        reduced.matches ||
        !card.button.isConnected ||
        card.button.classList.contains('vsTyping') ||
        now > f.deadline
      ) {
        stop(card)
        continue
      }
      if (now < f.delay) continue
      const caret = card.screen.querySelector('.vsCaret')
      const atNode = f.progress > 0.999
      const dest = new Vector2()
      if (atNode) {
        const rect = (caret || card.screen).getBoundingClientRect()
        dest.set(
          rect.left - box.left + (caret ? 0 : 10 * z),
          rect.top - box.top + (caret ? rect.height / 2 : 12 * z),
        )
      } else {
        const p = f.route.getPointAtLength(f.progress * f.length)
        dest.set(origin.left - box.left + p.x * z, origin.top - box.top + p.y * z)
      }
      if (!f.pos || f.pos.distanceTo(dest) > w * 0.7) f.pos = dest.clone()
      const old = f.pos.clone()
      const k = atNode ? 18 : 36
      f.pos.set(damp(old.x, dest.x, k, dt), damp(old.y, dest.y, k, dt))
      const { x, y } = f.pos
      const speed = old.distanceTo(f.pos)
      f.trail.push({ x, y, time: now })
      while (f.trail.length && now - f.trail[0].time > 240) f.trail.shift()
      if (speed > 0.3 && f.particles.length < 48) {
        for (let j = 0; j < Math.min(5, Math.ceil(speed / 6)); j++) {
          const v = new Vector2().random().subScalar(0.5).multiplyScalar(85)
          f.particles.push({
            p: old.clone().lerp(f.pos, Math.random()),
            v,
            life: 0.18 + Math.random() * 0.38,
          })
        }
      }
      ctx.save()
      ctx.globalAlpha = Math.min(1, (f.deadline - now) / 420)
      ctx.strokeStyle = ctx.shadowColor = ctx.fillStyle = f.color
      ctx.shadowBlur = 10
      ctx.lineCap = 'round'
      for (let i = 1; i < f.trail.length; i++) {
        const a = f.trail[i - 1],
          b = f.trail[i]
        ctx.lineWidth = 0.25 + (3 * i) / f.trail.length
        ctx.beginPath()
        ctx.moveTo(a.x, a.y)
        ctx.lineTo(b.x, b.y)
        ctx.stroke()
      }
      for (const p of f.particles) {
        p.p.addScaledVector(p.v, dt)
        p.life -= dt
        const size = Math.max(0, p.life * 4)
        ctx.fillRect(p.p.x, p.p.y, size, size)
      }
      f.particles = f.particles.filter((p) => p.life > 0)
      ctx.translate(x, y)
      if (!atNode || speed > 2) {
        ctx.beginPath()
        ctx.moveTo(0, 0)
        ctx.lineTo(6, 17)
        ctx.lineTo(9, 10)
        ctx.lineTo(17, 7)
        ctx.closePath()
        ctx.fill()
        ctx.strokeStyle = '#edfffa'
        ctx.lineWidth = 1
        ctx.stroke()
      } else ctx.fillRect(-1, -6, 2, 12)
      ctx.restore()
    }
    if (tracks.size) frame = requestAnimationFrame(render)
  }
  return { start, follow, stop }
}
