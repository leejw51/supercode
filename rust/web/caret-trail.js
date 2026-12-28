// Keep the light in document coordinates so earlier strokes stay with their text.
const colors = ['#62caff', '#57eac9', '#caffef']
const lifetime = 420
const capacity = 900

function painter(canvas, width, height) {
  const scale = Math.min(devicePixelRatio, 1.5)
  const gpu = window.dustGPU?.(canvas, width, height, scale, colors, capacity)
  if (gpu) return gpu
  canvas.width = width * scale
  canvas.height = height * scale
  const ctx = canvas.getContext('2d')
  ctx.scale(scale, scale)
  return {
    begin() {
      ctx.clearRect(0, 0, width, height)
    },
    draw(_, x, y, size, color, opacity) {
      ctx.globalAlpha = opacity
      ctx.fillStyle = colors[color]
      ctx.beginPath()
      ctx.arc(x, y, size / 2, 0, Math.PI * 2)
      ctx.fill()
    },
    end() {},
    dispose() {},
  }
}

export function caretTrail(body, caret, reduce) {
  const canvas = document.createElement('canvas')
  canvas.className = 'liveTrail'
  canvas.setAttribute('aria-hidden', 'true')
  // The viewport clips the fixed maximum panel size as the editor grows.
  const width = 920
  const height = 480
  const ink = painter(canvas, width, height)
  canvas.style.width = width + 'px'
  canvas.style.height = height + 'px'
  body.after(canvas)
  let frame,
    last,
    travel = 0
  const strokes = [],
    flecks = []

  function reset() {
    cancelAnimationFrame(frame)
    frame = last = undefined
    travel = strokes.length = flecks.length = 0
    canvas.hidden = true
  }

  function tick(now) {
    frame = undefined
    if (!canvas.isConnected || reduce.matches || !last || now - last.time > lifetime) return reset()
    const offset = body.scrollTop
    ink.begin()
    let n = 0
    const dot = (x, y, size, tone, alpha) => {
      if (n < capacity && alpha > 0.005) ink.draw(n++, x, y - offset, size, tone, alpha)
    }
    // A fine luminous edge under the baseline, with a soft, faster-decaying halo.
    for (let i = strokes.length - 1; i >= 0 && n < capacity - 24; i--) {
      const { a, b } = strokes[i]
      if (now - b.time > lifetime) break
      for (let x = b.x; x > a.x; x -= 1) {
        const f = (b.x - x) / (b.x - a.x)
        const age = Math.max(0, (now - b.time + f * (b.time - a.time)) / lifetime)
        if (age >= 1 || n >= capacity - 24) break
        const fade = (1 - age) ** 2
        dot(x, b.y, 5.5, 1, 0.055 * fade)
        dot(x, b.y, 1.4 + fade * 0.6, age > 0.34 ? 0 : 1, 0.72 * fade)
      }
    }
    for (const spark of flecks) {
      const t = Math.max(0, (now - spark.time) / lifetime)
      if (t >= 1) continue
      dot(
        spark.x - 5 * t,
        spark.y + spark.rise * (1 - Math.exp(-2 * t)),
        1.9 - t,
        2,
        0.65 * (1 - t) ** 2,
      )
    }
    dot(last.x, last.y, 6, 1, 0.32 * (1 - (now - last.time) / lifetime))
    ink.end(n)
    frame = requestAnimationFrame(tick)
  }
  function pulse() {
    if (reduce.matches || !body.clientWidth) return reset()
    const box = body.getBoundingClientRect()
    const rect = caret.getBoundingClientRect()
    const point = {
      x: rect.left - box.left + rect.width / 2,
      y: rect.bottom - box.top + body.scrollTop - 1,
      time: performance.now(),
    }
    // Never draw a long return stroke across code when the caret wraps.
    if (
      last &&
      Math.abs(last.y - point.y) < 2 &&
      point.x > last.x &&
      point.time - last.time < 150
    ) {
      const dx = point.x - last.x
      strokes.push({ a: last, b: point })
      if (strokes.length > 48) strokes.shift()
      travel += dx
      if (travel > 34) {
        travel = 0
        flecks.push({ ...point, rise: 4 + Math.random() * 6 })
        if (flecks.length > 12) flecks.shift()
      }
    }
    last = point
    canvas.hidden = false
    frame ??= requestAnimationFrame(tick)
  }
  window.addEventListener('resize', reset)
  reduce.addEventListener('change', reset)
  return {
    pulse,
    reset,
    stop() {
      reset()
      window.removeEventListener('resize', reset)
      reduce.removeEventListener('change', reset)
      ink.dispose()
      canvas.remove()
    },
  }
}
