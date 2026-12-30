import * as T from 'three'
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js'
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js'
import { clone } from 'three/addons/utils/SkeletonUtils.js'

// One shared rig for streaming drafts and completed patches.
// Coordinates use key pitches, seconds, and a 1920 x 1200 artboard.
export async function keyboard(c, data, resolution = 1) {
  const V = T.Vector3,
    Q = T.Quaternion,
    W = 1920,
    H = 1200
  const scene = new T.Scene(),
    cam = new T.PerspectiveCamera(27, W / H, 0.1, 100)
  cam.position.set(0, 19, 17)
  cam.lookAt(0, 0, 0)
  cam.setViewOffset(W, H, 0, -348, W, H)
  cam.updateMatrixWorld()
  const r = new T.WebGLRenderer({
    alpha: true,
    antialias: true,
    preserveDrawingBuffer: false,
  })
  r.setSize(W * resolution, H * resolution)
  const clamp = (x) => Math.max(0, Math.min(1, x)),
    ease = (x) => clamp(x) ** 2 * (3 - 2 * clamp(x)),
    pulse = (x) => Math.exp(-x * x)
  const screen = (p) => {
    let { x, y } = p.clone().project(cam)
    return [(1 + x) * 960, (1 - y) * 600]
  }
  function box(parent, w, h, d, y, color, rad = 0.07) {
    const o = new T.Mesh(
      new RoundedBoxGeometry(w, h, d, 2, rad),
      new T.MeshStandardMaterial({ color, metalness: 0.45, roughness: 0.36 }),
    )
    parent.add(o)
    o.position.y = y
    return o
  }

  box(scene, 15.7, 0.21, 6.15, 0.215, 0x929da8, 0.105).position.z = -0.32
  box(scene, 15.64, 0.09, 6.08, 0.35, 0xc8d0d6, 0.045).position.z = -0.32
  const keys = {}
  ;[
    [['esc', 1.5], ...Array.from({ length: 12 }, (_, i) => 'F' + (i + 1)), ['◉', 1.5]],
    [...'`1234567890-=', ['delete', 2]],
    [['tab', 1.5], ...'qwertyuiop[]', ['\\', 1.5]],
    [['caps', 1.75], ..."asdfghjkl;'", ['return', 2.25]],
    [['shift', 2.25], ...'zxcvbnm,./', ['⇧', 2.75]],
    [
      ['fn', 1],
      ['ctrl', 1],
      ['opt', 1.25],
      ['⌘', 1.25],
      [' ', 5],
      ['⌘ ', 1.25],
      ['alt', 1.25],
      ['←', 1],
      ['↕', 1],
      ['→', 1],
    ],
  ].forEach((row, i) => {
    let x = -7.5
    for (let item of row) {
      const [name, w] = typeof item === 'string' ? [item, 1] : item,
        g = new T.Group()
      g.position.set(x + w / 2, 0, i ? i - 3 : -2.85)
      x += w
      scene.add(g)
      const base = box(g, w - 0.075, 0.066, i ? 0.914 : 0.62, 0.406, 0x596271)
      const top = box(g, w - 0.122, 0.1, i ? 0.87 : 0.584, 0.48, 0xeff2f5, 0.05)
      const el = document.createElement('canvas')
      el.width = 128 * w
      el.height = 128
      const a = el.getContext('2d')
      a.textAlign = 'center'
      a.fillStyle = '#142237'
      a.font = 'bold ' + (name.length > 1 ? 24 : 34) + 'px Menlo'
      a.fillText(name.length === 1 ? name.toUpperCase() : name, 64 * w, 75)
      const label = new T.Mesh(
        new T.PlaneGeometry(w, 0.99),
        new T.MeshBasicMaterial({
          transparent: true,
          map: new T.CanvasTexture(el),
        }),
      )
      label.rotation.x = -Math.PI / 2
      label.position.y = 0.534
      g.add(label)
      keys[name] = { g, top, base, p: g.position.clone().setY(0.53) }
    }
  })
  scene.add(new T.HemisphereLight(0xffffff, 0x758594, 2.15))
  for (let s of [-1, 1]) {
    const l = new T.DirectionalLight(s < 0 ? 0xf0ffff : 0xcddfff, 1.15)
    l.position.set(s * 7, 4, -6)
    scene.add(l)
  }
  const light = new T.PointLight(0x38ffdf, 6, 3)
  scene.add(light)

  const hits = []
  function strike(ch, time) {
    const k =
      {
        '\n': 'return',
        '\t': 'tab',
        '{': '[',
        '}': ']',
        '(': '9',
        ')': '0',
        '<': ',',
        '>': '.',
        '+': '=',
        _: '-',
        ':': ';',
        '!': '1',
        '@': '2',
        '#': '3',
        $: '4',
        '%': '5',
        '^': '6',
        '&': '7',
        '*': '8',
        '?': '/',
        '"': "'",
        '|': '\\',
        '~': '`',
      }[ch] || ch.toLowerCase()
    if (!keys[k]) return
    const col = ['1qaz', '2wsx', '3edc', '45rtfgvb', '67yuhjnm', '8ik,', '9ol.'].findIndex((s) =>
      s.includes(k),
    )
    const side = col >= 0 && col < 4 ? -1 : 1,
      finger = k === ' ' ? 0 : col < 0 || k === 'return' ? 4 : col < 4 ? 4 - col : col - 3

    hits.push({ t: time, key: keys[k], side, finger })
  }
  const cosine = (u) => (1 - Math.cos(Math.PI * clamp(u))) / 2
  const expo = (u) =>
    u <= 0 ? 0 : u >= 1 ? 1 : u < 0.5 ? 2 ** (20 * u - 10) / 2 : 1 - 2 ** (-20 * u + 10) / 2
  function impact(dt) {
    if (dt < 0) return expo(1 + dt / 0.066)
    return Math.exp(-dt * 34) * Math.cos(dt * 63)
  }
  const charge = { value: 0 },
    phase = { value: 0 },
    hot = { value: new V() },
    energy = { value: 0 }
  const glass = new T.ShaderMaterial({
    transparent: true,
    uniforms: { hot, energy, phase, charge },
    vertexShader: `
#include <common>
#include <skinning_pars_vertex>
varying vec3 n,p,v;
void main(){
#include <beginnormal_vertex>
#include <skinbase_vertex>
#include <skinnormal_vertex>
#include <begin_vertex>
#include <skinning_vertex>
n=normalMatrix*objectNormal;
p=(modelMatrix*vec4(transformed,1.)).xyz;
v=-(modelViewMatrix*vec4(transformed,1.)).xyz;
gl_Position=projectionMatrix*vec4(-v,1.);
}`,
    fragmentShader: `
varying vec3 n,p,v;
uniform vec3 hot;
uniform float energy,phase,charge;
void main(){
vec3 N=normalize(n);
float edge=pow(1.-max(0.,dot(N,normalize(v))),2.);
float sky=max(0.,dot(N,normalize(vec3(-.5,.8,.32))));
float gloss=pow(sky,16.);
float impact=energy*exp(-1.7*distance(p,hot));
vec3 jade=vec3(.27,1.,.87),ice=vec3(.32,.66,1.);
vec3 tint=mix(ice,jade,.5-.5*N.x);
float lines=pow(.5+.5*cos(69.*p.z+24.*p.y+sin(9.*p.x)),12.);
float film=pow(max(0.,dot(N,normalize(vec3(.44,.54,.71)))),14.);
vec3 col=vec3(.024,.074,.15)+tint*(.29*sky+1.65*edge+.13*lines)+vec3(.22,.31,.52)*film+.38*gloss+impact*jade*2.;
float sweep=exp(-pow(abs(p.z+.3*p.x-6.+mod(phase*2.,12.)),2.)*3.);
col+=tint*(.07+.31*edge)*sweep;
vec3 surge=charge>0.?vec3(1.,.66,.13):vec3(1.,.27,.15);
col+=abs(charge)*surge*(.24+1.3*edge+.6*lines+.35*sky);
gl_FragColor=vec4(col,(.84+.15*edge+.06*sky)*(1.-smoothstep(3.7,5.9,p.z)));
}`,
  })
  function hand(model, side) {
    const group = new T.Group(),
      root = clone(model),
      bones = []
    group.scale.x = side
    scene.add(group)
    group.add(root)
    root.traverse((o) => {
      if (o.isBone) bones.push(o)
      if (o.isSkinnedMesh) {
        o.material = glass
        o.frustumCulled = false
      }
    })
    const scale = 43,
      rot = new Q()
        .setFromEuler(new T.Euler(0.24, 0.14, 0))
        .multiply(
          new Q().setFromRotationMatrix(
            new T.Matrix4().makeBasis(new V(0, 1, 0), new V(0, 0, 1), new V(1, 0, 0)),
          ),
        )
    root.quaternion.copy(rot)
    root.scale.setScalar(scale)
    const wrist = bones[0].position.clone(),
      center = wrist.clone().applyQuaternion(rot).multiplyScalar(scale)
    const rest = bones.map((b) =>
      b.position.clone().sub(wrist).applyQuaternion(rot).multiplyScalar(scale),
    )
    const quats = bones.map((b) => b.quaternion.clone()),
      inv = rot.clone().invert()

    // Depth-only geometry shares the posed skeleton.
    const surfaces = []
    root.traverse((o) => {
      if (o.isSkinnedMesh) surfaces.push(o)
    })
    for (const mesh of surfaces) {
      const pre = mesh.clone()
      pre.skeleton = mesh.skeleton
      pre.material = glass.clone()
      pre.material.transparent = false
      pre.material.colorWrite = false
      pre.renderOrder = 1
      mesh.parent.add(pre)
    }
    return (t, sip) => {
      const events = hits.filter((e) => e.side === side)
      const origin = new V(side === 1 ? 4.19 : 3.95, 1.01 + 0.06 * Math.sin(4 * t + side), 5.91)
      let shift = new V(),
        weight = 0.18
      for (const e of events) {
        const w = cosine(1 - Math.abs(t - e.t + 0.018) / 0.26)
        if (w < 0.002 || !e.finger) continue
        const delta = e.key.p.clone()
        delta.x *= side
        delta.sub(origin).sub(rest[1 + 5 * e.finger])
        shift.addScaledVector(
          new V(delta.x * 0.75, 0, (delta.z + (e.finger === 4 ? 1.95 : 2.85)) * 0.86),
          w,
        )
        weight += w
      }
      origin.add(shift.divideScalar(weight))
      origin.x = Math.max(origin.x, 3.43)
      if (side === 1 && sip) {
        origin.x += 3.6 * sip
        origin.y += 1.4 * sip
        origin.z -= 1.5 * sip
      }
      root.position.copy(origin).sub(center)
      for (let f = 0; f < 5; f++) {
        const i = 1 + 5 * f,
          start = rest[i],
          a = start.distanceTo(rest[i + 1]),
          b = rest[i + 1].distanceTo(rest[i + 2]),
          d = rest[i + 2].distanceTo(rest[i + 3])
        const target = start
          .clone()
          .add(new V([-1.63, -0.39, 0.18, 0.59, 1.08][f], 0, [-2.0, -2.88, -3.13, -2.82, -2.19][f]))
        target.y = (f ? 1.13 : 1.02) + 0.09 * Math.sin(10 * t + f * 2) - origin.y
        for (const e of events) {
          if (e.finger !== f || Math.abs(e.t - t) > 0.25) continue
          const dest = e.key.p.clone()
          dest.x = f ? side * dest.x : 1.58
          dest.y += 0.32 - 0.105 * impact(t - e.t)
          dest.sub(origin)
          if (f === 0) dest.x = Math.max(dest.x, -2.65)
          const blend = cosine(1 - Math.abs(t - e.t) / 0.127)
          const height = target.y
          target.lerp(dest, blend)
          target.y =
            height +
            (dest.y - height) *
              (t < e.t
                ? expo(1 + (t - e.t) / 0.105)
                : Math.exp((e.t - t) * 23) * Math.cos((t - e.t) * 27))
        }
        const axis = target.sub(start),
          len = Math.min(Math.max(axis.length(), 0.63 * (a + b + d)), 0.989 * (a + b + d))
        axis.normalize()
        const up = new V(0, 1, 0).addScaledVector(axis, -axis.y).normalize()
        if (!f) up.set(-0.38, 0.84, 0.42).addScaledVector(axis, -up.dot(axis)).normalize()
        const along = (a * a + len * len - (b + d) ** 2) / (2 * len)
        const joint = start
          .clone()
          .addScaledVector(axis, along)
          .addScaledVector(up, Math.sqrt(Math.max(0, a * a - along * along)))
        const end = start.clone().addScaledVector(axis, len)
        const pts = [
          start,
          joint,
          joint
            .clone()
            .lerp(end, b / (b + d))
            .addScaledVector(up, 0.085),
          end,
        ]
        let q
        for (let j = 0; j < 4; j++) {
          const bone = bones[i + j]
          bone.position.copy(pts[j]).applyQuaternion(inv).divideScalar(scale).add(wrist)
          if (j < 3)
            q = new Q().setFromUnitVectors(
              rest[i + j + 1]
                .clone()
                .sub(rest[i + j])
                .applyQuaternion(inv)
                .normalize(),
              pts[j + 1].clone().sub(pts[j]).applyQuaternion(inv).normalize(),
            )
          bone.quaternion.copy(q).multiply(quats[i + j])
        }
      }
    }
  }
  function glow(x, y, rgb, size, alpha) {
    const grad = c.createRadialGradient(x, y, 0, x, y, size)
    grad.addColorStop(0, 'rgba(' + rgb + ',' + alpha + ')')
    grad.addColorStop(1, 'rgba(' + rgb + ',0)')
    c.fillStyle = grad
    c.fillRect(x - size, y - size, size * 2, size * 2)
  }
  const mint = '54,255,212'
  function text(s, x, y, color, size = 32, font = 'Menlo', bold = false) {
    c.fillStyle = color
    c.font = (bold ? 'bold ' : '') + size + 'px ' + font
    c.fillText(s, x, y)
    return c.measureText(s).width
  }
  function ribbon(t, x, y, tx, ty, power, age, velocity) {
    c.save()
    c.globalCompositeOperation = 'lighter'
    c.globalAlpha = power
    const pt = (u, j = 0) => {
      const a = Math.sin(Math.PI * u),
        w = a * Math.sin(9 * u - t * 4 + j) * j * 6
      return [
        x * (1 - ease(u)) + tx * ease(u) + a * 122 * Math.sin(u * 5 + t * 1.4 + x * 0.006) + w,
        y + (ty - y) * u + a * 42 * Math.sin(u * 5 + t * 1.9) + w,
      ]
    }
    glow(x, y, mint, 115, 0.43)
    glow(x, y, mint, 32, 0.72)
    c.save()
    c.translate(x, y)
    c.scale(1, 0.027)
    glow(0, 0, mint, 160, 0.75)
    c.restore()
    for (const [width, opacity, j] of [
      [35, 0.035, 0],
      [14, 0.09, 0],
      [5, 0.28, 0],
      [1.7, 0.84, 0],
      [1, 0.45, 2],
      [1, 0.26, 4],
    ]) {
      c.beginPath()
      for (let i = 0; i <= 100; i++) c.lineTo(...pt(i / 100, j))
      c.lineWidth = width
      c.strokeStyle = 'rgba(65,228,207,' + opacity + ')'
      c.stroke()
    }
    for (let i = 0; i < 20 + velocity * 72; i++) {
      const u = (i * 0.618 + t * (0.44 + 0.23 * Math.sin(i))) % 1
      const [a, b] = pt(u, 1),
        spread = 65 * Math.sin(u * 3.14159)
      const xx = a + spread * Math.cos(32 * i + t),
        yy = b + spread * Math.sin(77 * i + t)
      if (i % 19 === 0) text(['{', ';', '+', '}'][i % 4], xx, yy, '#7effdd88', 20)
      else {
        c.fillStyle = i % 5 ? '#80ffef99' : '#ffeab7'
        const [sx, sy] = pt(Math.min(1, u + 0.002 + 0.015 * velocity ** 2), 1)
        c.beginPath()
        c.moveTo(xx, yy)
        c.lineTo(xx + sx - a, yy + sy - b)
        c.strokeStyle = c.fillStyle
        c.lineWidth = 1 + (i % 3)
        c.stroke()
      }
    }
    const p = pt(clamp(age * 5.8))
    glow(tx, ty, mint, 65, 0.45)
    glow(...p, mint, 27, 0.65)
    c.restore()
  }
  const model = (
    await new GLTFLoader().parseAsync(
      Uint8Array.from(atob(data), (x) => x.charCodeAt(0)).buffer,
      '',
    )
  ).scene
  const hands = [hand(model, -1), hand(model, 1)]

  function draw(t, tx, ty, power, velocity = 0, beam = null, boost = 0, sip = 0) {
    const last = hits.filter((e) => e.t <= t).at(-1),
      next = hits.find((e) => e.t > t)
    const point = (e) => {
      const p = e.key.p.clone()
      if (!e.finger) p.x = 1.46
      return p
    }
    const pos = last || next ? point(last || next) : new V()
    if (next && last) pos.lerp(point(next), ease((t - last.t) / (next.t - last.t)))
    hot.value.copy(pos)
    phase.value = t % 60
    charge.value = boost
    energy.value = power
    light.position.copy(pos)
    light.position.y = 1.2
    light.intensity = power * 4
    const waveColor = new T.Color(boost > 0 ? 0xffa416 : 0xff4625)
    for (const key of Object.values(keys)) {
      let hit = 0,
        lit = 0
      for (const e of hits)
        if (e.key === key) {
          hit += impact(t - e.t)
          lit += pulse((t - e.t) / (t < e.t ? 0.05 : 0.19))
        }
      key.g.position.y = -0.069 * Math.min(1, hit)
      key.top.material.emissive.setHex(0x00c9ac).multiplyScalar(1.3 * lit)
      if (boost) {
        const wave = pulse((key.p.x - 8 + Math.abs(boost) * 16) / 2.3)
        key.top.material.emissive.lerp(waveColor, 0.88 * wave)
        key.top.material.color.setHex(0xeff2f5).multiplyScalar(1 - 0.72 * wave)
      } else key.top.material.color.setHex(0xeff2f5)
      key.base.material.emissive.copy(key.top.material.emissive)
    }
    hands.forEach((f) => f(t, sip))
    r.render(scene, cam)

    c.drawImage(r.domElement, 0, 0, W, H)
    // In the live console only a confirmed execution can energize the arc.
    if (boost > 0) {
      ribbon(t, ...screen(keys.a.p), ...screen(keys.return.p), boost, boost, 1)
    }
    if (!power || beam === false) return
    const stageInk = c
    if (beam) c = beam
    try {
      for (const e of hits) {
        const age = t - e.t
        if (age < 0 || age > 0.28) continue
        const p = e.key.p.clone()
        if (!e.finger) p.x = 1.46
        const strength = ease(age / 0.065) * (1 - ease((age - 0.065) / 0.205))
        ribbon(t, ...screen(p), tx, ty, strength * 0.55 * power, age, velocity)
      }
    } finally {
      c = stageInk
    }
  }
  return {
    draw,
    strike,
    hits,
    dispose() {
      scene.traverse((o) => {
        o.geometry?.dispose()
        o.material?.map?.dispose()
        o.material?.dispose()
        o.skeleton?.dispose()
      })
      r.dispose()
    },
  }
}
