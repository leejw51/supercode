import { keyboard } from "../../rust/web/keyboard.js";
const W = 1920,
  H = 1200,
  canvas = document.querySelector("canvas");
canvas.width = W;
canvas.height = H;
const c = canvas.getContext("2d"),
  clamp = (x) => Math.max(0, Math.min(1, x)),
  ease = (x) => clamp(x) ** 2 * (3 - 2 * clamp(x));
const code = assets.code,
  hits = [];
let time = 0.48,
  offset = code.indexOf("    let mut");
for (let m of code.slice(offset).matchAll(/\n *|[a-z]{1,2}|./g)) {
  hits.push({ t: time, ch: m[0][0], end: offset + m.index + m[0].length });
  time += m[0][0] === "\n" ? 0.105 : 0.055;
}
window.duration = time + 1.3;
function glow(x, y, rgb, size, alpha) {
  const grad = c.createRadialGradient(x, y, 0, x, y, size);
  grad.addColorStop(0, "rgba(" + rgb + "," + alpha + ")");
  grad.addColorStop(1, "rgba(" + rgb + ",0)");
  c.fillStyle = grad;
  c.fillRect(x - size, y - size, size * 2, size * 2);
}
const mint = "54,255,212",
  blue = "54,133,255",
  logo = new Image();
logo.src = "data:image/svg+xml;base64," + assets.logo;
function text(s, x, y, color, size = 32, font = "Menlo", bold = false) {
  c.fillStyle = color;
  c.font = (bold ? "bold " : "") + size + "px " + font;
  c.fillText(s, x, y);
  return c.measureText(s).width;
}
function editor(t, last, finish) {
  c.drawImage(logo, 88, 35, 58, 58);
  text("SUPERCODE", 165, 75, "#eef7ff", 34, "Arial", true);
  text(" / ", 410, 74, "#40556d", 29);
  text("Vibe Coding", 485, 74, "#9cb0c5", 30, "Arial");
  text("src  /  sort.rs", 845, 74, "#b7cadf", 26);
  text(
    finish ? "✓  Passed" : "●  Live",
    1650,
    74,
    "#76ffcf",
    27,
    "Menlo",
    true,
  );
  c.fillStyle = "#1c3444";
  c.fillRect(88, 124, 1744, 1);
  const lines = code.slice(0, last?.end ?? offset).split("\n");
  let scroll = hits
    .filter((e, i) =>
      code.slice(hits[i - 1]?.end ?? offset, e.end).includes("\n"),
    )
    .slice(5)
    .reduce((n, e) => n + ease((t - e.t) / 0.18), 0);
  let x, y;
  c.save();
  c.beginPath();
  c.rect(0, 147, W, 490);
  c.clip();
  lines.forEach((line, i) => {
    y = 199 + (i - scroll) * 54;
    x = 325;
    const active = i === lines.length - 1;
    if (active) {
      const g = c.createLinearGradient(170, 0, 1550, 0);
      g.addColorStop(0, "#0d373c");
      g.addColorStop(1, "#09263700");
      c.fillStyle = g;
      c.fillRect(170, y - 41, 1380, 57);
      c.fillStyle = "#57fad3";
      c.fillRect(170, y - 41, 4, 57);
    }
    text(
      String(i + 1).padStart(2, " "),
      212,
      y - 2,
      active ? "#76ffdc" : "#53697c",
      27,
    );
    for (const part of line.match(/\w+|./g) || []) {
      const col = /^(fn|mut|let|if|for|in)$/.test(part)
        ? "#be9eff"
        : /^(partition|swap|len)$/.test(part)
          ? "#5feaca"
          : /^(usize|i32|\d+)$/.test(part)
            ? "#ffc181"
            : "#deeafa";
      x += text(part, x, y, col, 36);
    }
  });
  c.restore();
  c.fillStyle = "#ddfff5";
  c.fillRect(x + 4, y - 34, 5, 43);
  glow(x + 6, y - 12, mint, 55, 0.4);
  if (finish) {
    c.save();
    c.globalAlpha = finish;
    c.fillStyle = "#0c2a30";
    c.beginPath();
    c.roundRect(1080, 510, 730, 89, 20);
    c.fill();
    text("✓", 1114, 567, "#65ffcc", 36);
    text(assets.result, 1178, 566, "#c6ffec", 32);
    c.restore();
  }
  return [x + 6, y - 12];
}
async function run() {
  const rig = await keyboard(c, assets.hand);
  for (const e of hits) rig.strike(e.ch, e.t);
  await logo.decode();
  window.draw = (t) => {
    const last = hits.filter((e) => e.t <= t).at(-1),
      finish = ease((t - time) / 0.46);
    c.fillStyle = "#050b14";
    c.fillRect(0, 0, W, H);
    glow(890, 820, mint, 820, 0.085);
    glow(1730, 790, blue, 790, 0.1);
    const [tx, ty] = editor(t, last, finish);
    rig.draw(t, tx, ty, 1 - finish, 1);
  };
  if (!window.capture) {
    let prev = performance.now(),
      t = 0,
      paused = false;
    window.onclick = () => (paused = !paused);
    window.onkeydown = (e) => {
      if (e.code === "Space") {
        paused = false;
        t = 0;
      }
    };
    function tick(now) {
      if (!paused) t = (t + (now - prev) / 1000) % window.duration;
      prev = now;
      window.draw(t);
      requestAnimationFrame(tick);
    }
    requestAnimationFrame(tick);
  }
}
run();
