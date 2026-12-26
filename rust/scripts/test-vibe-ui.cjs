const { chromium, webkit } = require('playwright'),
  assert = require('node:assert/strict')
;(async () => {
  const { outputFiles } = await require('esbuild').build({
    stdin: {
      resolveDir: process.cwd(),
      contents: `
    import {gridLayout} from './web/vibe-layout.js'
    import {showMode} from './web/vibe-controls.js'
    Object.assign(window,{gridLayout,showMode})
  `,
    },
    bundle: true,
    write: false,
  })
  for (const type of [chromium, webkit]) {
    const b = await type.launch(type === webkit ? {} : { channel: 'chrome' })
    try {
      const p = await b.newPage({ reducedMotion: 'no-preference' })
      await p.setContent(
        '<html lang="ko"><body><button id="vibeMode"><span id="vibeModeLabel"></span></button><div id="vibeModeInfo"></div><div id="box" style="position:relative;transform:scale(1)"><div id="master" class="vsMaster" style="position:absolute;left:0px;top:0px;width:264px;height:264px"><button id="vibeMasterZoom">Master</button></div><div class="vsNode" id="node" data-id="test" style="position:absolute;width:264px;height:264px;left:330px;top:0px"><span class="vsHead">Header</span></div><svg><path id="line"/></svg></div></body></html>',
      )
      await p.addScriptTag({ content: outputFiles[0].text })
      await p.evaluate(() => {
        const grid = (window.grid = gridLayout(
          master,
          new Map([
            [
              'test',
              {
                t: { id: 'test' },
                button: node,
                wire: line,
                parts: [[node, 0, 0]],
                originalPath: 'M0 0L300 30',
              },
            ],
          ]),
          () => {},
        ))
        box.onpointerdown = (e) => grid.begin(e, 1)
        box.onpointermove = (e) => grid.track(e)
        box.onpointerup = (e) => grid.end(e)
      })
      for (const [mode, label] of [
        ['cloud', '완전 클라우드'],
        ['hybrid', '하이브리드'],
        ['local', '완전 로컬'],
      ]) {
        await p.evaluate((m) => showMode(m, true, false), mode)
        assert.equal(await p.innerText('#vibeModeLabel'), label)
        assert.equal(
          await p.getAttribute('#vibeMode', 'data-signal'),
          mode === 'cloud' ? 'cloud' : 'local',
        )
        assert.equal(await p.locator('#vibeModeInfo section').count(), 3)
      }
      await p.evaluate(() => showMode('hybrid', true, true))
      assert.equal(await p.innerText('#vibeModeLabel'), '클라우드 자문 중')
      assert.equal(await p.getAttribute('#vibeMode', 'data-signal'), 'cloud')
      await p.evaluate(() => showMode('hybrid', false, false))
      assert.equal(await p.locator('.vsProcessing').count(), 0)
      const h = await p.locator('.vsHead').boundingBox()
      await p.mouse.move(h.x + 4, h.y + 5)
      await p.mouse.down()
      await p.mouse.move(h.x + 54, h.y + 55, { steps: 5 })
      await p.mouse.up()
      assert.deepEqual(await p.evaluate(() => grid.snapshot(['test'])), { test: [380, 50] })
      await p.evaluate(() => {
        grid.restore({ ...grid.snapshot(['test']), hidden: [20, 30] })
      })
      await p.evaluate(() => {
        const before = grid.capture()
        grid.arrange()
        node.style.left = '330px'
        node.style.top = '0px'
        grid.animateFrom(before)
        if (!box.classList.contains('vsArranging')) throw Error('Animation did not start')
      })
      assert.deepEqual(await p.evaluate(() => grid.snapshot(['test', 'hidden'])), {
        hidden: [20, 30],
      })
      await p.waitForSelector('.vsArranging', { state: 'detached' })
      assert.equal(await p.evaluate(() => node.offsetLeft), 330)
      await p.emulateMedia({ reducedMotion: 'reduce' })
      assert.equal(
        await p.evaluate(() => {
          grid.animateFrom(grid.capture())
          return box.classList.contains('vsArranging')
        }),
        false,
      )
      console.log(type.name(), 'passed badges, drag, animated arrange, reduced motion')
    } finally {
      await b.close()
    }
  }
})().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
