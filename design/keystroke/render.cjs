const { chromium } = require("../../rust/node_modules/playwright"),
  fs = require("node:fs"),
  { spawn } = require("node:child_process");
async function launch() {
  const { outputFiles } =
    await require("../../rust/node_modules/esbuild").build({
      entryPoints: ["scene.js"],
      bundle: true,
      write: false,
      nodePaths: ["../../rust/node_modules"],
      minify: true,
    });
  const { execFileSync } = require("node:child_process");
  const build = fs.mkdtempSync(
    require("node:path").join(require("node:os").tmpdir(), "keystroke-"),
  );
  let result;
  try {
    execFileSync("rustc", ["demo.rs", "-o", build + "/demo"]);
    result = execFileSync(build + "/demo")
      .toString()
      .trim();
  } finally {
    fs.rmSync(build, { recursive: true, force: true });
  }
  const html =
    "<!-- " +
    ["HAND-LICENSE.md", "../../rust/node_modules/three/LICENSE"]
      .map((p) => fs.readFileSync(p, "utf8"))
      .join(" ") +
    ' --><!doctype html><meta charset="UTF-8"><title>Supercode · Keystroke</title><style>body{margin:0;display:grid;place-items:center;background:#040910;height:100dvh}canvas{max-width:100vw;max-height:100dvh;display:block}</style><canvas></canvas><script>window.assets=' +
    JSON.stringify({
      hand: fs.readFileSync("../../rust/web/hand.glb", "base64"),
      logo: fs.readFileSync("../../rust/web/icon.svg", "base64"),
      code: fs.readFileSync("demo.rs", "utf8").split("\n\n")[0],
      result,
    }) +
    ";</script><script>" +
    outputFiles[0].text.replace(/<\/script/gi, "<\\/script") +
    "</script>";
  const dir = "/tmp/sc-key-art/";
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(dir + "Keystroke.html", html);
  const browser = await chromium.launch({
    channel: "chrome",
    args: [
      "--enable-unsafe-swiftshader",
      "--disable-background-timer-throttling",
    ],
  });
  try {
    const p = await browser.newPage();
    p.on("console", (m) => console.log(m.text().slice(0, 600)));
    p.on("pageerror", (e) => console.error(e.message));
    await p.addInitScript(() => (window.capture = true));
    await p.goto("file://" + dir + "Keystroke.html");
    await p.waitForFunction(() => window.draw != null, null, { timeout: 7000 });
    const frame = async (t) =>
      Buffer.from(
        await p.evaluate((t) => {
          window.draw(t);
          return document
            .querySelector("canvas")
            .toDataURL("image/jpeg", 0.97)
            .split(",")[1];
        }, t),
        "base64",
      );
    if (process.argv[2] === "movie") {
      let fps = 60,
        n = Math.ceil(fps * (await p.evaluate(() => window.duration)));
      const ff = spawn(
        "ffmpeg",
        [
          "-y",
          "-loglevel",
          "error",
          "-f",
          "image2pipe",
          "-framerate",
          String(fps),
          "-vcodec",
          "mjpeg",
          "-i",
          "-",
          "-an",
          "-c:v",
          "libx264",
          "-pix_fmt",
          "yuv420p",
          "-preset",
          "fast",
          "-crf",
          "15",
          "-movflags",
          "+faststart",
          dir + "Keystroke.mp4",
        ],
        { stdio: ["pipe", "inherit", "inherit"] },
      );
      for (let i = 0; i < n; i++) {
        if (i % 60 === 0) console.log(i, n);
        if (!ff.stdin.write(await frame(i / fps)))
          await require("node:events").once(ff.stdin, "drain");
      }
      ff.stdin.end();
      const [status] = await require("node:events").once(ff, "exit");
      if (status) throw Error("encoding");
    } else
      for (let t of process.argv.slice(2))
        fs.writeFileSync(dir + t + ".jpg", await frame(+t));
  } finally {
    await browser.close();
  }
}
launch().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
