// Sample only visible line boxes. No screen capture or copying chat text into textures.
const random = Math.random
const clamp = (x) => Math.max(0, Math.min(1, x))
const palette = ['#63ffd1', '#afffe4', '#f1ffff', '#64c6ff', '#a492ff']
// Invert the mask easing so dust keeps its own velocity as the wave accelerates.
const span = 2 ** 2.5 - 1
function launchTime(position) {
  const u = clamp((position + 0.07) / 1.14)
  const t = Math.log2(1 + Math.min(u, 1 - u) * 2 * span) / 5
  return (u < 0.5 ? t : 1 - t) * 1010
}
function grains(article, frame, dots) {
  const range = document.createRange()
  for (const element of article.querySelectorAll('.who,pre,img')) {
    range.selectNodeContents(element)
    const boxes =
      element.tagName === 'IMG' ? [element.getBoundingClientRect()] : range.getClientRects()
    for (const box of boxes) {
      if (box.bottom <= frame.top || box.top >= frame.bottom) continue
      const width = Math.min(frame.width, box.width)
      const n = Math.min(18000 - dots.length, 750, (width * box.height) / 42)
      for (let i = 0; i < n; i++) {
        const x = box.left - frame.left + random() * width
        const y = box.top - frame.top + random() * box.height
        const front = (0.54 * x) / frame.width + 0.46 * (1 - y / frame.height)
        dots.push({
          x,
          y,
          launch: launchTime(front + (random() - 0.5) * 0.065),
          seed: random() * 6.28,
          drift: (random() - 0.24) * 156,
          lift: 35 + random() * 137,
          size: 1.15 + random() ** 3 * 3.5,
          color: Math.floor(random() * palette.length),
        })
      }
    }
  }
}

// The same motion also works on browsers with WebGL disabled.
function cpu(canvas, w, h, scale) {
  canvas.width = w * scale
  canvas.height = h * scale
  const ctx = canvas.getContext('2d')
  ctx.scale(scale, scale)
  return {
    begin() {
      ctx.clearRect(0, 0, w, h)
    },
    draw(i, x, y, size, color, alpha) {
      ctx.fillStyle = palette[color]
      ctx.globalAlpha = alpha
      ctx.fillRect(x, y, size, size)
      if (size > 2.3) {
        ctx.globalAlpha = alpha * 0.13
        ctx.fillRect(x - size, y - size, size * 3, size * 3)
      }
    },
  }
}

export function dissolveHistory(log, reduce) {
  window.stopDust?.()
  const frame = log.getBoundingClientRect()
  if (document.hidden || reduce.matches || !frame.width || !frame.height) return
  const layer = document.createElement('div'),
    paper = document.createElement('div'),
    canvas = document.createElement('canvas')
  const dots = [],
    visible = []
  for (const article of log.querySelectorAll('article')) {
    const box = article.getBoundingClientRect()
    if (box.top >= frame.bottom) break
    if (box.bottom <= frame.top) continue
    visible.push([article, box])
    grains(article, frame, dots)
  }
  if (!dots.length) return
  const { width: w, height: h } = frame
  layer.className = 'historyDust'
  layer.inert = true
  layer.setAttribute('aria-hidden', 'true')
  Object.assign(layer.style, {
    left: frame.left + 'px',
    top: frame.top + 'px',
    width: w + 'px',
    height: h + 'px',
  })
  for (const [article, box] of visible) {
    Object.assign(article.style, {
      position: 'absolute',
      left: box.left - frame.left + 'px',
      top: box.top - frame.top + 'px',
      width: box.width + 'px',
      margin: '0',
    })
    paper.append(article)
  }
  layer.append(paper, canvas)
  document.body.append(layer)
  let raf, painter
  function stop() {
    cancelAnimationFrame(raf)
    layer.remove()
    log.classList.remove('dustReveal')
    document.removeEventListener('visibilitychange', stop)
    window.removeEventListener('resize', stop)
    reduce.removeEventListener('change', stop)
    window.stopDust = undefined
    painter?.dispose?.()
  }
  window.stopDust = stop
  document.addEventListener('visibilitychange', stop)
  window.addEventListener('resize', stop)
  reduce.addEventListener('change', stop)
  log.classList.add('dustReveal')
  const angle = Math.atan2(0.54 * h, 0.46 * w)
  let start
  function tick(now) {
    start ??= now
    const elapsed = now - start
    if (elapsed >= 1580 || !log.offsetWidth || log.querySelector('article')) return stop()
    // Normalized exponential ease-in/out, with a softer center for legibility.
    const t = clamp(elapsed / 1010)
    const ease = (2 ** (Math.min(t, 1 - t) * 5) - 1) / span / 2
    const front = (t < 0.5 ? ease : 1 - ease) * 1.14 - 0.07
    paper.style.maskImage =
      'linear-gradient(' +
      angle +
      'rad,transparent ' +
      (front - 0.045) * 100 +
      '%,black ' +
      (front + 0.045) * 100 +
      '%)'
    painter.begin()
    let count = 0
    for (const p of dots) {
      const age = (elapsed - p.launch) / 570
      if (age < 0 || age >= 1) continue
      const d = 1 - Math.exp(-2.7 * age)
      const curl = Math.sin(p.seed + age * 5 + p.y * 0.019)
      const x = p.x + d * (p.drift + curl * 27) + age * age * 50
      const y = p.y - d * p.lift + age * curl * 34
      const alpha = (1 - age) ** 1.1 * (0.82 + 0.18 * Math.sin(age * 21 + p.seed))
      painter.draw(count++, x, y, p.size * (1 - age * 0.6), p.color, alpha)
    }
    painter.end?.(count)
    raf = requestAnimationFrame(tick)
  }
  try {
    const scale = Math.min(devicePixelRatio, 2)
    painter =
      window.dustGPU?.(canvas, w, h, scale, palette, dots.length) || cpu(canvas, w, h, scale)
    raf = requestAnimationFrame(tick)
  } catch {
    stop()
  }
}
