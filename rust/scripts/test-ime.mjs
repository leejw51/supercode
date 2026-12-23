import assert from 'node:assert/strict'
import { build } from 'esbuild'
import { chromium, webkit } from 'playwright'

const bundle = await build({
  stdin: {
    resolveDir: process.cwd(),
    contents: `
  import {Terminal} from '@xterm/xterm'
  import {UnicodeGraphemesAddon} from '@xterm/addon-unicode-graphemes'
  import {bindIME} from './web/ime.js'
  const term=window.term=new Terminal({allowProposedApi:true,cols:50,rows:8})
  term.loadAddon(new UnicodeGraphemesAddon())
  term.open(document.querySelector('#pty'))
  bindIME(term)
  term.focus()
  window.sent=[]
  term.onData(text=>sent.push(text))
`,
  },
  write: false,
  bundle: true,
})
for (const engine of process.env.TEST_WEBKIT ? [chromium, webkit] : [chromium]) {
  const browser = await engine.launch(
    engine === chromium ? { channel: process.env.BROWSER_CHANNEL || 'chrome' } : {},
  )
  try {
    const page = await browser.newPage()
    await page.setContent('<div id="pty"></div>')
    await page.addStyleTag({ path: 'web/terminal.bundle.css' })
    await page.addScriptTag({ content: bundle.outputFiles[0].text })
    const result = await page.evaluate(async () => {
      const area = term.textarea,
        preview = document.querySelector('.composition-view')
      const settle = () => new Promise((r) => setTimeout(r, 20))
      const write = (text) => new Promise((resolve) => term.write(text, resolve))
      const frames = []
      let prefix
      function compose(type, data) {
        area.dispatchEvent(new CompositionEvent('composition' + type, { data, bubbles: true }))
      }
      function start(...stages) {
        prefix = area.value
        compose('start', '')
        for (const text of stages) {
          compose('update', text)
          area.value = prefix + text
          area.dispatchEvent(
            new InputEvent('input', {
              inputType: 'insertCompositionText',
              data: text,
              isComposing: true,
              bubbles: true,
            }),
          )
          frames.push(preview.textContent)
        }
      }
      function finish(actual, eventText = actual) {
        compose('end', eventText)
        area.value = prefix + actual
      }
      await write('$ ')
      await settle()
      start('ㅎ', '하', '항')
      finish('하', '항')
      start('ㅇ', '이')
      await settle()
      const waiting = preview.textContent
      const before = preview.getBoundingClientRect().left
      // Remote echo arrives AFTER the next compositionupdate, while typing is paused.
      await write('하')
      await settle()
      const delta = preview.getBoundingClientRect().left - before
      const cell = document.querySelector('.xterm-screen').getBoundingClientRect().width / term.cols
      const visible = preview.textContent
      const early = sent.join('')
      finish('이')
      await settle()
      await write('이')
      await settle()
      // WebKit can report just the current syllable in compositionupdate.
      start('하')
      compose('update', '이')
      area.value = prefix + '하이'
      area.dispatchEvent(
        new InputEvent('input', {
          inputType: 'insertCompositionText',
          data: '이',
          isComposing: true,
          bubbles: true,
        }),
      )
      const singleRange = preview.textContent
      finish('하이')
      await settle()
      await write('하이')
      await settle()
      for (const [phonetic, word] of [
        ['にほん', '日本'],
        ['zhongwen', '中文'],
        ['하', '하'],
        ['하', '하'],
        ['취', ''],
      ]) {
        start(phonetic, word)
        for (const key of ['Backspace', 'Enter']) {
          area.dispatchEvent(
            new KeyboardEvent('keydown', {
              key,
              isComposing: true,
              bubbles: true,
              keyCode: key === 'Enter' ? 13 : 8,
            }),
          )
        }
        finish(word)
        await settle()
      }
      const previous = sent.join('')
      // A key event without isComposing must not end an active marked range.
      await write('\r\n$ ')
      await settle()
      sent.length = 0
      start('ㅎ')
      await settle()
      const korean = [preview.textContent]
      for (const [key, text] of [
        ['k', '하'],
        ['d', '항'],
        ['l', '하이'],
      ]) {
        area.dispatchEvent(
          new KeyboardEvent('keydown', {
            key,
            keyCode: key.toUpperCase().charCodeAt(0),
            bubbles: true,
            cancelable: true,
          }),
        )
        compose('update', text)
        area.value = prefix + text
        area.dispatchEvent(
          new InputEvent('input', {
            inputType: 'insertCompositionText',
            data: text,
            bubbles: true,
          }),
        )
        await settle()
        korean.push(preview.classList.contains('active') ? preview.textContent : '')
      }
      const premature = sent.join('')
      finish('하이')
      await settle()
      const confirmed = sent.join('')
      await write('하이')
      await settle()
      sent.length = 0
      area.dispatchEvent(new KeyboardEvent('keydown', { keyCode: 229, bubbles: true }))
      start('ㅎ')
      await settle()
      for (const text of ['하', '항', '하이']) {
        compose('update', text)
        area.dispatchEvent(
          new InputEvent('input', {
            inputType: 'insertCompositionText',
            data: text,
            bubbles: true,
          }),
        )
      }
      const stalePreview = preview.textContent
      compose('end', '하이')
      area.dispatchEvent(
        new InputEvent('input', {
          inputType: 'insertFromComposition',
          data: '하이',
          bubbles: true,
        }),
      )
      area.dispatchEvent(new KeyboardEvent('keyup', { keyCode: 229, bubbles: true }))
      await settle()
      return {
        confirmed,
        stalePreview,
        korean,
        premature,
        frames,
        singleRange,
        waiting,
        early,
        visible,
        delta,
        cell,
        sent: previous,
      }
    })
    assert.deepEqual([...result.frames.slice(1, 3), result.waiting], ['하', '항', '하이'])
    assert.equal(result.singleRange, '하이')
    assert.equal(result.waiting, '하이')
    assert.equal(result.early, '하')
    assert.equal(result.visible, '이')
    assert(result.cell > 0 && Math.abs(result.delta - result.cell * 2) < 1, JSON.stringify(result))
    assert.equal(result.sent, '하이하이日本中文하하')
    assert.equal(result.confirmed, '하이')
    assert.equal(result.stalePreview, '하이')
    await page.keyboard.press('Space')
    const final = await page.evaluate(() => sent.join(''))
    assert.deepEqual(
      { frames: result.korean, early: result.premature, final },
      { frames: ['ㅎ', '하', '항', '하이'], early: '', final: '하이 ' },
    )
    // Korean keyboards can replace the previous character with ordinary
    // input events, without a surrounding compositionstart/compositionend.
    const edits = await page.evaluate(async () => {
      const area = term.textarea,
        preview = document.querySelector('.composition-view')
      const prefix = area.value
      sent.length = 0
      const frames = []
      function edit(value, data, inputType) {
        area.value = prefix + value
        area.dispatchEvent(new InputEvent('input', { inputType, data, bubbles: true }))
      }
      for (const [value, data] of [
        ['ㅎ', 'ㅎ'],
        ['하', '하'],
        ['항', '항'],
        ['하', '하'],
        ['하이', '이'],
        ['하이', '이'],
      ]) {
        if (value === '항') edit('', null, 'deleteContentBackward')
        area.dispatchEvent(new KeyboardEvent('keydown', { key: data, keyCode: 229, bubbles: true }))
        edit(value, data, value === data ? 'insertText' : 'insertReplacementText')
        area.dispatchEvent(new KeyboardEvent('keyup', { key: data, keyCode: 229, bubbles: true }))
        await new Promise((resolve) => setTimeout(resolve, 10))
        frames.push(preview.textContent)
      }
      return { frames, sent: sent.join('') }
    })
    assert.deepEqual(edits, { frames: ['ㅎ', '하', '항', '하', '하이', '하이'], sent: '' })
    await page.keyboard.press('Space')
    assert.equal(await page.evaluate(() => sent.join('')), '하이 ')
    console.log(
      engine.name(),
      'passed delayed SSH echo, Korean finals, repeats and Japanese/Chinese candidates',
    )
  } finally {
    await browser.close()
  }
}
