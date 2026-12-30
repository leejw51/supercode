import {
  Mesh,
  Texture,
  BufferAttribute,
  BufferGeometry,
  WebGLRenderer,
  PlaneGeometry,
  Points,
  ShaderMaterial,
  AdditiveBlending,
  MathUtils,
  OrthographicCamera,
  Scene,
  InstancedMesh,
  BoxGeometry,
  MeshBasicMaterial,
  Object3D,
  Color,
} from 'three'
let renderer, scene, camera, mesh, frame
const dummy = new Object3D(),
  count = 56
window.burst = (rect) => {
  if (document.hidden) return
  if (!renderer) {
    const canvas = document.createElement('canvas')
    if (!canvas.getContext('webgl2', { alpha: true })) return
    canvas.id = 'sparks'
    document.body.append(canvas)
    renderer = new WebGLRenderer({ canvas, alpha: true })
    renderer.setPixelRatio(Math.min(devicePixelRatio, 1.5))
    scene = new Scene()
    mesh = new InstancedMesh(new BoxGeometry(5, 5, 5), new MeshBasicMaterial(), count)
    mesh.frustumCulled = false
    for (let i = 0; i < count; i++)
      mesh.setColorAt(i, new Color([0x83ffd5, 0xffc788, 0x77aaff, 0xc2aaff][i % 4]))
    scene.add(mesh)
  }
  cancelAnimationFrame(frame)
  renderer.setSize(innerWidth, innerHeight)
  camera = new OrthographicCamera(0, innerWidth, innerHeight, 0, 0.1, 800)
  camera.position.z = 400
  const velocities = Array.from({ length: count }, () => {
    const a = Math.random() * 6.283,
      s = 90 + Math.random() * 370
    return [Math.cos(a) * s, Math.sin(a) * s + 110]
  })
  const start = performance.now()
  renderer.domElement.hidden = false
  function step(now) {
    const t = (now - start) / 1000
    if (t >= 0.85 || document.hidden) {
      renderer.domElement.hidden = true
      return
    }
    const d = (1 - Math.exp(-3 * t)) / 3
    velocities.forEach(([vx, vy], i) => {
      dummy.position.set(
        rect.x + rect.width / 2 + vx * d,
        innerHeight - rect.y - rect.height / 2 + vy * d - 175 * t * t,
        i,
      )
      dummy.rotation.set(i + 5 * t, i * 2 + 4 * t, i * 3 - 6 * t)
      dummy.scale.setScalar(1 - t / 0.85)
      dummy.updateMatrix()
      mesh.setMatrixAt(i, dummy.matrix)
    })
    mesh.instanceMatrix.needsUpdate = true
    renderer.render(scene, camera)
    frame = requestAnimationFrame(step)
  }
  frame = requestAnimationFrame(step)
}

// A single draw call for a shallow 3D field. Settle to a static frame when idle.
let wakeFlux
window.fluxScene = (canvas, reduced) => {
  if (wakeFlux) return wakeFlux()
  const context = canvas.getContext('webgl2', { alpha: true, antialias: false })
  if (!context) return
  const gpu = new WebGLRenderer({ canvas, context, alpha: true })
  const field = new Scene()
  const lens = new OrthographicCamera(-1, 1, 1, -1, 0.1, 10)
  lens.position.z = 3
  const uniforms = { time: { value: 0 }, tilt: { value: 0 }, ratio: { value: 1 } }
  const material = new ShaderMaterial({
    uniforms,
    transparent: true,
    depthWrite: false,
    blending: AdditiveBlending,
    vertexShader: `
      uniform float time, tilt, ratio;
      varying float intensity;
      void main() {
        float x = position.x + .09 * position.y;
        float z = position.y;
        float t = time * .45;
        float y = .25 * sin(x*4.0 + z*1.6 + t) + .14 * sin(7.*x - z - t)
                   + z*.34 + tilt*(.12 + z*.14);
        intensity = smoothstep(-.36, .48, x) * (.24 + .17 * sin(x*8.-t*3.+z*3.))
          * (1. - smoothstep(.48, 1., abs(z)));
        gl_Position = projectionMatrix * modelViewMatrix * vec4(x,y,z,1.);
        gl_PointSize = ratio * (1.7 + z*.65);
      }`,
    fragmentShader: `
      varying float intensity;
      void main() {
        float a = 1. - smoothstep(.15,.5,length(gl_PointCoord - .5));
        gl_FragColor = vec4(.28,.92,1.,intensity*a);
      }`,
  })
  field.add(new Points(new PlaneGeometry(2.24, 2, 206, 19), material))
  let raf = 0,
    previous = 0,
    until = 0,
    target = 0,
    visible = false
  function paint(now) {
    raf = 0
    if (!visible || reduced.matches || document.hidden || !canvas.clientWidth) return
    const dt = Math.min(0.05, (now - previous) / 1000)
    previous = now
    const amount = Math.min(1, Math.max(0, (until - now) / 1000))
    uniforms.time.value += dt * amount
    uniforms.tilt.value = MathUtils.damp(uniforms.tilt.value, target, 5, dt)
    gpu.render(field, lens)
    if (amount) raf = requestAnimationFrame(paint)
  }
  wakeFlux = () => {
    until = performance.now() + 3000
    if (!raf && visible && !reduced.matches) raf = requestAnimationFrame(paint)
  }
  const banner = canvas.parentElement
  banner.addEventListener('pointermove', (e) => {
    target = (2 * (e.clientY - banner.getBoundingClientRect().top)) / banner.clientHeight - 1
    wakeFlux()
  })
  banner.addEventListener('pointerleave', () => {
    target = 0
    wakeFlux()
  })
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting
    if (visible) wakeFlux()
  }).observe(canvas)
  new ResizeObserver(() => {
    if (!canvas.clientWidth) return
    uniforms.ratio.value = Math.min(devicePixelRatio, 1.5)
    gpu.setPixelRatio(uniforms.ratio.value)
    gpu.setSize(canvas.clientWidth, canvas.clientHeight, false)
    wakeFlux()
  }).observe(canvas)
}

// One point cloud for the bright cores and their soft halos.
window.dustGPU = (canvas, w, h, scale, palette, capacity) => {
  if (!canvas.getContext('webgl2', { alpha: true })) return
  const gpu = new WebGLRenderer({ canvas, alpha: true })
  gpu.setPixelRatio(scale)
  gpu.setSize(w, h, false)
  const cloud = new Scene(),
    view = new OrthographicCamera(-1, 1, 1, -1, 0, 1)
  const geometry = new BufferGeometry()
  const pos = new BufferAttribute(new Float32Array(capacity * 3), 3)
  const tint = new BufferAttribute(new Float32Array(capacity * 4), 4)
  const colors = palette.map((hex) => new Color(hex).convertLinearToSRGB())
  geometry.setAttribute('position', pos)
  geometry.setAttribute('tint', tint)
  const material = new ShaderMaterial({
    transparent: true,
    depthTest: false,
    depthWrite: false,
    vertexShader: `
      attribute vec4 tint;
      varying vec4 ink;
      void main(){
        ink=tint;
        gl_Position=vec4(position.xy,0.,1.);
        gl_PointSize=position.z;
      }`,
    fragmentShader: `
      varying vec4 ink;
      void main(){
        float r=length(gl_PointCoord-0.5);
        float core=1.-smoothstep(.05,.16,r);
        float glow=1.-smoothstep(.0,.49,r);
        gl_FragColor=vec4(ink.rgb,ink.a*(core+.34*glow*glow));
      }`,
  })
  const points = new Points(geometry, material)
  points.frustumCulled = false
  cloud.add(points)
  return {
    begin() {},
    draw(i, x, y, size, index, alpha) {
      const c = colors[index]
      pos.setXYZ(i, (x * 2) / w - 1, 1 - (y * 2) / h, size * scale * 4)
      tint.setXYZW(i, c.r, c.g, c.b, alpha)
    },
    end(n) {
      geometry.setDrawRange(0, n)
      pos.needsUpdate = tint.needsUpdate = true
      gpu.render(cloud, view)
    },
    dispose() {
      geometry.dispose()
      material.dispose()
      gpu.dispose()
      gpu.forceContextLoss()
    },
  }
}

// Share one tiny GPU surface for all visible workspace icons.
let iconPass
function makeIconPass() {
  const canvas = document.createElement('canvas')
  if (!canvas.getContext('webgl2', { alpha: true })) return
  const renderer = new WebGLRenderer({ canvas, alpha: true })
  renderer.setSize(120, 120, false)
  const scene = new Scene(),
    camera = new OrthographicCamera(-1, 1, 1, -1, 0, 2)
  const textures = new Map()
  const uniforms = { art: { value: null }, progress: { value: 0 }, removing: { value: 0 } }
  const mat = new ShaderMaterial({
    uniforms,
    transparent: true,
    depthTest: false,
    vertexShader: `varying vec2 vUv;
    void main(){vUv=uv;gl_Position=vec4(position.xy,0.,1.);}`,
    fragmentShader: `
    varying vec2 vUv;
    uniform sampler2D art;
    uniform float progress,removing;
    float hash(vec2 p) {
      vec3 p3 = fract(p.xyx*.1031);
      p3 += dot(p3,p3.yzx+33.33);
      return fract((p3.x+p3.y)*p3.z);
    }
    void main(){
      vec2 cell=floor(vUv*36.);
      float seed=hash(cell);
      float drift=hash(cell.yx+17.);
      // Each fragment follows a curved path into the file or lifts away from it.
      float distanceToEdge=mix(1.-progress,progress,removing);
      vec2 flow=vec2(sin(seed*6.28+progress*3.14)*.11,.28*(.3+drift));
      vec2 source=vUv-flow*distanceToEdge*distanceToEdge;
      float grain=1.-smoothstep(.08,.44,length(fract(vUv*36.)-.5));
      float t=mix(progress,1.-progress,removing);
      vec2 uv=source;
      vec4 pixel=texture2D(art,uv);
      float wave=dot(uv,vec2(.38,.62))+.16*(seed-.5);
      float edge=t*1.34-.17-wave;
      float reveal=smoothstep(-.045,.02,edge);
      float light=1.-smoothstep(.0,.13,abs(edge));
      vec3 glow=mix(vec3(.51,1.,.88),vec3(1.,.68,.58),removing);
      vec3 color=mix(pixel.rgb,glow,light);
      float sparks=grain*smoothstep(.48,.96,seed)*sin(progress*3.14159);
      float rim=exp(-abs(edge)*52.);
      gl_FragColor=vec4(color+glow*(rim*.55+sparks*.7),pixel.a*max(reveal,sparks));
    }`,
  })
  scene.add(new Mesh(new PlaneGeometry(2, 2), mat))
  return (ctx, img, t, remove) => {
    if (!textures.has(img.src)) {
      const texture = new Texture(img)
      texture.needsUpdate = true
      textures.set(img.src, texture)
    }
    uniforms.art.value = textures.get(img.src)
    uniforms.progress.value = t
    uniforms.removing.value = Number(remove)
    renderer.render(scene, camera)
    ctx.clearRect(0, 0, 120, 120)
    ctx.drawImage(canvas, 0, 0)
  }
}
window.drawFileEffect = (ctx, img, t, remove) => {
  iconPass ??= makeIconPass()
  if (!iconPass) return false
  iconPass(ctx, img, t, remove)
  return true
}

import handData from './hand.glb'
import { keyboard } from './keyboard.js'
let rig, owner, keyFrame, idle
const stage = document.createElement('canvas')
stage.className = 'keyStage'
stage.setAttribute('aria-hidden', 'true')
stage.width = 1152
stage.height = 720
const ink = stage.getContext('2d')
ink.scale(0.6, 0.6)

// Limit GPU work to one visible editor, including during rapid file changes.
// A transparent layer connects the physical key to the live DOM caret,
// including when the editor and keyboard are in different scroll containers.
function beamLayer() {
  const canvas = document.createElement('canvas')
  canvas.className = 'keyBeam'
  canvas.setAttribute('aria-hidden', 'true')
  const ctx = canvas.getContext('2d')
  return {
    remove() {
      canvas.remove()
    },
    place(rect, scale, target) {
      const log = target?.closest('#log')
      if (!log || !target.isConnected) return null
      const box = log.getBoundingClientRect()
      const cursor = target.getBoundingClientRect()
      if (
        cursor.bottom < box.top ||
        cursor.top > box.bottom ||
        cursor.left < box.left ||
        cursor.left > box.right
      )
        return null
      const left = Math.floor(Math.min(box.left, rect.left))
      const top = Math.floor(Math.min(box.top, rect.top))
      const width = Math.ceil(Math.max(box.right, rect.right) - left)
      const height = Math.ceil(rect.bottom - top)
      const ratio = Math.min(1.5, devicePixelRatio)
      if (
        canvas.width !== Math.ceil(width * ratio) ||
        canvas.height !== Math.ceil(height * ratio)
      ) {
        canvas.width = Math.ceil(width * ratio)
        canvas.height = Math.ceil(height * ratio)
        canvas.style.width = width + 'px'
        canvas.style.height = height + 'px'
      }
      canvas.style.left = left + 'px'
      canvas.style.top = top + 'px'
      if (!canvas.isConnected) document.body.append(canvas)
      ctx.resetTransform()
      ctx.clearRect(0, 0, canvas.width, canvas.height)
      ctx.scale(ratio, ratio)
      ctx.translate(rect.left - left, rect.top - top)
      ctx.scale(1 / scale, 1 / scale)
      return { ctx, cursor }
    },
  }
}
window.keyStroke = async (body, caret, chunk, target) => {
  const port = body.parentElement
  if (!port || !body.isConnected || !port.clientWidth || document.hidden) return
  clearTimeout(idle)
  rig ??= keyboard(ink, handData, 0.6)
  const engine = await rig
  if (!caret.isConnected || !body.isConnected || document.hidden) return
  clearTimeout(idle)
  const persistent = port.classList.contains('taskKeys')
  if (owner?.caret !== caret) {
    owner?.stop()
    clearTimeout(idle)
    const pad = document.createElement('div')
    pad.className = 'keyDeck'
    pad.setAttribute('aria-hidden', 'true')
    const log = port.closest('#log')
    const pinned = log && log.scrollHeight - log.clientHeight - log.scrollTop < 65
    port.append(pad, stage)
    if (persistent) {
      stage.getAnimations().forEach((a) => a.cancel())
      stage.animate([{ opacity: 0 }, { opacity: 1 }], 250)
    }
    if (pinned) log.scrollTop = log.scrollHeight
    engine.hits.length = 0
    const beam = persistent ? beamLayer() : null
    owner = {
      caret,
      last: 0,
      beat: 0,
      speed: 0,
      stop() {
        cancelAnimationFrame(keyFrame)
        beam?.remove()
        stage.remove()
        pad.remove()
        owner = null
        idle = setTimeout(() => {
          engine.dispose()
          rig = null
        }, 30000)
      },
    }
    const tick = (now) => {
      try {
        const dt = now - owner.last
        if (
          (!persistent && dt > 1050) ||
          !caret.isConnected ||
          document.hidden ||
          !port.clientWidth ||
          matchMedia('(prefers-reduced-motion: reduce)').matches
        )
          return owner.stop()
        const chargeAge = (now - Number(port.dataset.boost || -5000)) / 1000
        const boost =
          chargeAge >= 0 && chargeAge < 1.7
            ? (port.dataset.scene === 'error' ? -1 : 1) *
              (chargeAge < 0.85 ? chargeAge / 0.85 : (1.7 - chargeAge) / 0.85)
            : 0
        if (!boost && persistent && dt > 420 && now - owner.painted < 65) {
          keyFrame = requestAnimationFrame(tick)
          return
        }
        owner.painted = now
        const rect = stage.getBoundingClientRect()
        const scale = 1920 / rect.width
        const layer = dt < 380 && beam?.place(rect, scale, owner.target)
        if (!layer) beam?.remove()
        const cursor = layer?.cursor || caret.getBoundingClientRect()
        const t = now / 1000
        ink.clearRect(0, 0, 1920, 1200)
        const fade = persistent ? 1 : Math.max(0, Math.min(1, (1050 - dt) / 320))
        stage.style.opacity = fade
        engine.draw(
          t,
          (cursor.left - rect.left) * scale,
          (cursor.top + cursor.height / 2 - rect.top) * scale,
          fade * Math.max(0, Math.min(1, (380 - dt) / 160)),
          owner.speed,
          layer?.ctx,
          boost,
        )
        keyFrame = requestAnimationFrame(tick)
      } catch {
        owner?.stop()
      }
    }
    keyFrame = requestAnimationFrame(tick)
  }
  // Mounting the keyboard is not a keystroke.
  if (!chunk) return
  owner.target = target
  const now = performance.now()
  owner.speed =
    0.6 * owner.speed + 0.4 * Math.min(1, (chunk.length / Math.max(1, now - owner.last)) * 1.8)
  owner.last = now
  if (now - owner.beat < 53) return
  owner.beat = now
  const t = now / 1000
  while (engine.hits.length && engine.hits[0].t < t - 0.38) engine.hits.shift()
  // Fast rendering can reveal several characters in a frame. Follow the caret.
  engine.strike(chunk.at(-1), t + 0.025)
}
window.stopKeys = (caret) => {
  if (owner?.caret === caret) owner.stop()
}
