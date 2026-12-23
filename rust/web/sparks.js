import {
  WebGLRenderer,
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
