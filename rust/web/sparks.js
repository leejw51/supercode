import {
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
