const { chromium } = require('playwright')
const fs = require('node:fs')
const assert = require('node:assert')
;(async () => {
  const browser =
    process.env.BROWSER_CHANNEL === 'webkit'
      ? await require('playwright').webkit.launch({
          env: { ...process.env, HOME: process.env.PLAYWRIGHT_HOME || process.env.HOME },
        })
      : await chromium.launch({
          channel: process.env.BROWSER_CHANNEL || 'chrome',
          headless: true,
        })
  try {
    const probe = require('./ui-probe.cjs')
    let broken = true
    const server = require('node:http').createServer((req, res) => {
      res.setHeader('Content-Type', req.url === '/plain' ? 'text/plain' : 'text/html')
      if (req.url === '/frames') return res.end('<iframe src="/form"></iframe>')
      if (req.url === '/form')
        return res.end(`
        <select aria-label="Language"><option value="en">English</option><option value="ko">한국어</option></select>
        <input type="checkbox" aria-label="Enable">
        <button onclick="if (confirm('Save?') && document.querySelector('input').checked) this.textContent='Saved'">Apply</button>
      `)
      if (req.url === '/radio')
        return res.end('<input id="a" type="radio" name="group"><input id="b" type="radio" name="group">')
      res.end(
        `<button onclick="document.querySelector('span').textContent='${broken ? 'wrong' : 'moved'}'">Go</button><span>ready</span>`,
      )
    })
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
    try {
      const spec = {
        url: 'http://127.0.0.1:' + server.address().port,
        steps: [
          { action: 'click', selector: 'button' },
          { action: 'expect', selector: 'span', value: 'moved' },
        ],
      }
      await assert.rejects(probe(browser, { ...spec, url: 'https://example.invalid' }), /loopback/)
      await assert.rejects(probe(browser, { ...spec, url: spec.url + '/plain' }), /HTML document/)
      await assert.rejects(probe(browser, spec), /Timeout/)
      broken = false
      assert.match(await probe(browser, spec), /PASS 1/)
      const radios = { url: spec.url + '/radio', steps: [
        { action: 'check', selector: '#a', value: true },
        { action: 'check', selector: '#b', value: true },
        { action: 'checked', selector: '#a', value: true },
      ] }
      await assert.rejects(probe(browser, radios), /Selection mismatch/)
      radios.steps[2].value = false
      assert.match(await probe(browser, radios), /PASS 1/)
      const framed = {
        url: spec.url + '/frames',
        trace: true,
        steps: [
          { frame: 'iframe', role: 'combobox', name: 'Language', action: 'select', value: 'ko' },
          { frame: 'iframe', selector: 'select', action: 'value', value: 'ko' },
          { frame: 'iframe', role: 'checkbox', name: 'Enable', action: 'check', value: true },
          {
            frame: 'iframe',
            role: 'button',
            name: 'Apply',
            action: 'click',
            dialog: { type: 'confirm', message: 'Save?', accept: true },
          },
          { frame: 'iframe', role: 'button', name: 'Saved', action: 'visible' },
        ],
      }
      const trace = await probe(browser, framed)
      assert.match(trace, /PASS 2/)
      assert.equal(JSON.parse(trace.split('\n')[1]).length, 5)
      assert.doesNotMatch(trace, /Language|Save|iframe/)
      framed.steps[3].dialog.message = 'Wrong'
      await assert.rejects(probe(browser, framed), /Unexpected dialog at step 4/)
      console.log('PASS iframe, accessible form controls, dialogs and timing trace')
      console.log('PASS browser interaction failure and replay')
    } finally {
      server.close()
    }
    const ctx = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 390, height: 844 },
    })
    const p = await ctx.newPage()
    const errors = []
    p.on('pageerror', (e) => errors.push(e.message))
    const webkit = browser.browserType().name() === 'webkit'
    p.setDefaultTimeout(webkit ? 20000 : 8000)
    await p.goto('https://127.0.0.1:18845')
    await p.waitForSelector('#login')
    let { generateMnemonic } = await import(process.cwd() + '/node_modules/@scure/bip39/index.js')
    let { wordlist } = await import(
      process.cwd() + '/node_modules/@scure/bip39/wordlists/english.js'
    )
    const words = generateMnemonic(wordlist)
    const code = fs
      .readFileSync(
        fs
          .readFileSync(process.env.HOME + '/server.log', 'utf8')
          .match(/Owner setup file: (.+)/)[1],
        'utf8',
      )
      .trim()
    let proof
    p.on('request', (r) => {
      if (r.postData()?.includes(words)) throw Error('unexpected secret')
      if (r.url().endsWith('/api') && r.postDataJSON?.()?.action === 'login')
        proof = r.postDataJSON()
    })
    await p.click('#generate')
    assert.equal((await p.textContent('#phrase')).split(' ').length, 24)
    await p.fill('#code', code)
    await p.fill('#words', words)
    await p.click('#unlock')
    await p.waitForSelector('#desk')
    assert.equal(
      await p.evaluate(
        async (proof) =>
          (
            await fetch('/api', {
              method: 'POST',
              headers: { 'content-type': 'application/json' },
              body: JSON.stringify(proof),
            })
          ).status,
        proof,
      ),
      401,
    )
    assert((await p.textContent('#log')).includes('demo.txt'))

    const remembered = await p.evaluate(() => localStorage.getItem('supercode.login.v1'))
    assert(remembered && !remembered.includes(words))
    assert.deepEqual(Object.keys(JSON.parse(remembered)).sort(), ['data', 'iv'])
    await ctx.clearCookies()
    await p.reload()
    await p.waitForSelector('#desk')
    assert.equal(await p.evaluate(() => localStorage.getItem('supercode.login.v1')), remembered)
    console.log('PASS encrypted login after cookie loss')
    async function savedHistory() {
      const [download] = await Promise.all([
        p.waitForEvent('download'),
        p.click('header #saveSession'),
      ])
      assert(download.suggestedFilename().endsWith('.jsonl'))
      const data = fs.readFileSync(await download.path(), 'utf8')
      return data.trimEnd().split('\n').map(line => JSON.parse(line))
    }
    if (webkit) {
      await p.waitForSelector('#log .shell')
      const original = await savedHistory()
      assert(original.some(row => row.content.includes('demo.txt')))
      await p.fill('#input', '!echo webkit-edit')
      await p.click('#send')
      await p.waitForSelector('.shell pre:text("webkit-edit")')
      await p.locator('#log .user .contextEdit').last().click()
      await p.click('.contextConfirm')
      await p.waitForFunction(() => !document.querySelector('#log').textContent.includes('webkit-edit'))
      assert.equal(await p.inputValue('#input'), '!echo webkit-edit')
      assert.deepEqual(await savedHistory(), original)
      await p.fill('#input', '')
      console.log('PASS WebKit session rewind and JSONL export')
    }
    if (!webkit) {
      await p.click('#modelQuick')
      await p.fill('#secret', 'test-replacement')
      await p.click('#replaceKey')
      await p.waitForSelector('#keySaved')
      for (const label of ['Claude Code CLI', 'Grok CLI', 'Codex CLI']) {
        await p.click('#providers button:has-text("' + label + '")')
        assert(await p.isHidden('#secret'))
        assert.equal(await p.inputValue('#model'), 'default')
        if (label === 'Claude Code CLI') {
          assert(await p.isHidden('#loadModels'))
        } else {
          await p.waitForSelector('#models:visible')
          const expected = label === 'Grok CLI'
            ? ['default', 'grok-demo', 'grok-other']
            : ['default', 'codex-demo']
          assert.deepEqual(await p.locator('#models option').allTextContents(), expected)
          await p.selectOption('#models', expected[1])
          assert.equal(await p.inputValue('#model'), expected[1])
        }
        await p.click('#checkCli')
        await p.waitForSelector('#keyStatus:text("Signed in")')
      }
      await p.click('#apply')
      await p.waitForSelector('#status:text("Codex CLI")')
      assert(await p.isHidden('#models'))
      assert.equal(await p.getAttribute('#loadModels', 'aria-expanded'), 'false')
      assert.equal(await p.textContent('#modelResult'), '')
      assert.equal(await p.inputValue('#model'), 'codex-demo')
      await p.click('#loadModels')
      await p.waitForSelector('#models:visible')
      assert.equal(await p.inputValue('#models'), 'codex-demo')
      await p.click('#providers button:has-text("OpenAI")')
      await p.click('#apply')
      await p.waitForSelector('#status:text("OpenAI")')
      console.log('PASS CLI login checks, keyless activation and return to API mode')
      await p.click('#webChoose')
      assert.equal(await p.locator('#webFont option').count(), 53)
      const missing = await p.evaluate(async () => {
        const missing = []
        for (const opt of document.querySelectorAll('#webFont option')) {
          if (!opt.value) continue
          try {
            if (!(await document.fonts.load('16px "' + opt.value + '"', 'W한')).length)
              missing.push(opt.value)
          } catch {
            missing.push(opt.value)
          }
        }
        return missing
      })
      assert.deepEqual(missing, [])
      console.log('PASS all fonts')
      await p.selectOption('#webFont', 'Nanum Gothic')
      await p.click('#webSave')
      await p.click('#providers button:has-text("Ollama")')
      assert(await p.isChecked('#advisorEnabled'))
      assert.equal(await p.inputValue('#advisorProvider'), 'openai')
      await p.selectOption('#advisorProvider', 'codex-cli')
      await p.waitForSelector('#advisorModels:visible')
      assert.equal(await p.inputValue('#advisorModel'), 'codex-demo')
      await p.selectOption('#advisorModels', 'default')
      assert.equal(await p.inputValue('#advisorModel'), 'default')
      assert.match(await p.textContent('#advisorHint'), /Codex CLI/)
      await p.selectOption('#advisorProvider', 'openai')
      assert(await p.isHidden('#advisorModels'))
      assert(await p.isVisible('#advisorModel'))
      assert(await p.inputValue('#advisorModel'))
      await p.uncheck('#advisorEnabled')
      assert(await p.isDisabled('#advisorModel'))
      assert(await p.isDisabled('#advisorProvider'))
      for (const model of ['muse-glimmer-1.5:30b', 'inkling-2-mini:26b-a5b-nvfp4']) {
        await p.selectOption('#localPreset', model)
        assert.equal(await p.inputValue('#model'), model)
      }
      await p.route('**/api', (route) =>
        route.request().postDataJSON().action === 'models'
          ? route.fulfill({ json: { models: ['qwen3:1.7b', 'test-model'] } })
          : route.continue(),
      )
      await p.click('#loadModels')
      await p.waitForSelector('#models')
      await p.unroute('**/api')
      await p.selectOption('#models', 'qwen3:1.7b')
      assert.equal(await p.inputValue('#model'), 'qwen3:1.7b')
      await p.click('#logs')
      await p.waitForSelector('.event')
      console.log('PASS PWA', await p.textContent('#protocol'), 'key, font, models, logs')
      await p.click('#notes')
      await p.fill('#name', 'Notes')
      await p.fill('#noteTags', '한글, #東京')
      await p.fill('#body', 'Test')
      await p.click('#save')
      await p.click('#list button:has-text("#東京")')
      assert((await p.inputValue('#noteTags')).includes('#한글'))
      await p.click('#overview')
      await p.waitForSelector('#metrics .metric')
      assert.equal(await p.locator('#engineTimes').count(), 1)
      await p.waitForSelector('#taskTokens:text("No token usage reported")')
      for (const id of ['local', 'cloud'])
        await p.waitForSelector('#' + id + 'Tokens:text("0 tokens")')
      let calls = 0
      await p.route('**/api', (route) => {
        if (route.request().postDataJSON().action !== 'task-usage') return route.continue()
        calls++
        const usage = (n) => ({
          calls,
          tokens: calls * n,
          input: calls * (n - 10),
          output: calls * 10,
          cost: 'USD 0.10 · KRW 130 · HKD 0.78',
        })
        return route.fulfill({
          json: { task: { ...usage(90), performance: [{slot:null,ai:1230,queue:0,bash:100,calls:1,tokens:90,cache:20,repeats:1}] }, local: usage(60), cloud: usage(30), unknown: usage(20) },
        })
      })
      await p.click('#reloadStats')
      await p.waitForSelector('#taskTokens:text("90 tokens")')
      await p.waitForSelector('#taskTokens:text("180 tokens")')
      await p.waitForSelector('#engineTimes td:text("1.23s")')
      assert.equal(await p.textContent('#localTokens'), '120 tokens')
      assert.equal(await p.textContent('#cloudTokens'), '60 tokens')
      assert.match(await p.textContent('#cloudCost'), /USD.*KRW.*HKD/)
      assert.match(await p.textContent('#usageUnknown'), /40 reported tokens/)
      assert.match(await p.textContent('#taskBreakdown'), /160 input · 20 output · 2 API calls/)
      assert.match(await p.textContent('#taskCost'), /USD.*KRW.*HKD/)
      assert.equal(await p.textContent('#localShare'), '67%')
      assert.equal(await p.textContent('#cloudShare'), '33%')
      assert(await p.locator('#dashboard').evaluate(el => el.scrollWidth <= el.clientWidth))
      const report = await p.evaluate(() => api('vibe-status', { summaryOnly: true }))
      assert.deepEqual(Object.keys(report).sort(), ['hasBatch', 'performance', 'running', 'summary'])
      await p.emulateMedia({ reducedMotion: 'reduce' })
      assert(await p.isHidden('#flux'))
      await p.emulateMedia({ reducedMotion: 'no-preference' })
      if (process.env.UI_PREVIEW) {
        await p.locator('#dashboard').evaluate(el => el.scrollTop = 0)
        await p.screenshot({path:'target/dashboard-mobile.png'})
        await p.setViewportSize({width: 1440, height: 1024})
        await p.waitForTimeout(450)
        await p.screenshot({path:'target/dashboard-desktop.png'})
        await p.setViewportSize({width: 390, height: 844})
      }
      await p.unroute('**/api')
      console.log('PASS dashboard token updates, share charts and private batch summary')
      await p.click('#records')
      await p.waitForSelector('#hits button')
      await p.click('#album')
      await p.fill('#assetTags', '#자료')
      await p.setInputFiles('#assetFiles', 'web/icon-192.png')
      await p.waitForSelector('#tiles button')
      await p.click('#tiles button')
      await p.waitForFunction(() => document.querySelector('#assetView img')?.naturalWidth === 192)
      await p.click('#closeAsset')
      await p.click('#chat')
      const image = fs.readFileSync('web/icon-192.png', 'base64')
      let asked = false
      await p.route('**/api', (route) => {
        const body = route.request().postDataJSON()
        if (body.action === 'capture') return route.fulfill({ json: { image } })
        if (body.action === 'run' && body.input === 'check-screen') {
          asked = body.images[0] === image
          return route.fulfill({ json: { ok: true, output: 'test' } })
        }
        return route.continue()
      })
      await p.click('#capture')
      await p.waitForSelector('#screenPreview')
      await p.fill('#screenQuestion', 'check-screen')
      await p.click('#askScreen')
      for (let i = 0; i < 50 && !asked; i++) await p.waitForTimeout(100)
      assert(asked)
      await p.unroute('**/api')
      console.log('PASS album and synthetic screen question')

      let request, decision, stopped, selection
      await p.route('**/api', async (route) => {
        const body = route.request().postDataJSON()
        if (body.action === 'run' && body.input === 'approval-fixture') {
          request = route
          return
        }
        if (body.action === 'progress') {
          return route.fulfill({
            json: {
              busy: true,
              workers: [
                { number: 1, id: 'first' },
                { number: 2, id: 'second' },
              ],
              question: selection ? null : { worker: 2, id: 'question', question: 'Which format?', choices: ['CSV', '<JSON>'] },
              approval: { worker: 1, id: 'single', command: 'echo <test>' },
            },
          })
        }
        if (body.action === 'answer-question') {
          selection = body
          return route.fulfill({ json: { ok: true } })
        }
        if (body.action === 'cancel-worker') {
          stopped = body
          return route.fulfill({ json: { ok: true } })
        }
        if (body.action === 'approve-bash') {
          decision = body
          await route.fulfill({ json: { ok: true } })
          return request.fulfill({ json: { ok: true, output: 'test' } })
        }
        return route.continue()
      })
      await p.fill('#input', 'approval-fixture')
      await p.click('#send')
      await p.waitForSelector('#bashApproval')
      assert.equal(await p.textContent('#approvalCommand'), 'echo <test>')
      assert.match(await p.textContent('#approvalTitle'), /Worker 1/)
      await p.click('#codingQuestion button:has-text("<JSON>")')
      await p.waitForSelector('#codingQuestion', { state: 'hidden' })
      assert.equal(selection.choice, 1)
      assert.equal(selection.question, 'question')
      assert(!decision)
      await p.click('#workerControls button:has-text("Stop worker 2")')
      await p.click('#allowBash')
      await p.waitForSelector('#send:enabled')
      assert.equal(stopped.worker, 'second')
      assert.equal(stopped.session, decision.session)
      assert.equal(decision.approval, 'single')
      assert.equal(decision.allow, true)
      assert.equal(decision.session, request.request().postDataJSON().session)
      await p.unroute('**/api')
      console.log('PASS single-command approval')

      await p.click('#newSession')
      await p.fill('#sessionName', 'Network review')
      await p.click('#confirmSession')
      await p.waitForSelector('#sessions .chosen:text("Network review")')
      await p.fill('#input', '!echo Coding-Test')
      await p.click('#send')
      await p.waitForSelector('.shell pre:text("Coding-Test")')
      await p.click('#sessions button:last-child')
      await p.waitForSelector('.shell pre:text("demo.txt")')
      assert(!(await p.textContent('#log')).includes('Coding-Test'))
      await p.click('#sessions button:first-child + button')
      await p.waitForSelector('.shell pre:text("Coding-Test")')
      await p.waitForTimeout(450)
      console.log('PASS separate session histories')
      await p.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: { writeText: async text => { window.copiedText = text } },
        })
      })
      await p.click('header #copySession')
      await p.waitForFunction(() => window.copiedText?.includes('OUTPUT') && window.copiedText.includes('Coding-Test'))
      const saved = await savedHistory()
      assert.deepEqual(saved.map(row => row.role), ['user', 'command', 'shell'])
      assert.equal(saved[0].content, '!echo Coding-Test')
      assert(saved[2].content.includes('Coding-Test'))
      await p.click('#log .user .contextCopy')
      await p.waitForFunction(() => window.copiedText === '!echo Coding-Test')
      await p.evaluate(() => { delete navigator.clipboard })
      for (const value of ['edit-this','discard-this']) {
        await p.fill('#input','!echo '+value)
        await p.click('#send')
        await p.waitForSelector('.shell pre:text("'+value+'")')
      }
      await p.fill('#input','keep draft')
      const editPrompt=p.locator('#log .user .contextEdit').nth(1)
      await editPrompt.click()
      await p.click('.contextCancel')
      assert.equal(await p.inputValue('#input'),'keep draft')
      assert.equal(await p.locator('#log .user').count(),3)
      await editPrompt.click()
      await p.click('.contextConfirm')
      await p.waitForFunction(()=>document.querySelectorAll('#log .user').length===1)
      assert.equal(await p.inputValue('#input'),'!echo edit-this')
      assert(!(await p.textContent('#log')).includes('discard-this'))
      await p.fill('#input','!echo revised')
      await p.click('#send')
      await p.waitForSelector('.shell pre:text("revised")')
      await p.locator('#log .shell .contextRemove').last().click()
      await p.click('.contextConfirm')
      await p.waitForFunction(()=>document.querySelectorAll('#log .shell').length===1)
      assert.equal(await p.locator('#log .command').count(),1)
      await p.locator('#log .user .contextRemove').last().click()
      await p.click('.contextConfirm')
      await p.waitForFunction(()=>document.querySelectorAll('#log .user').length===1)
      assert((await p.textContent('#log')).includes('Coding-Test'))
      console.log('PASS session copy, edit, cancel, resubmit, paired removal')
      await p.click('#cwdButton')
      await p.waitForSelector('#folderParent')
      await p.fill('#sessionName', 'Network review 2')
      await p.fill('#baseFolder', '..')
      await p.click('#confirmSession')
      await p.waitForFunction(
        () => document.querySelector('#cwdButton').title.endsWith('/project') === false,
      )
      await p.reload()
      await p.waitForSelector('#sessions .chosen:text("Network review 2")')
      await p.fill('#input', '!pwd')
      await p.click('#send')
      await p.waitForFunction(() =>
        [...document.querySelectorAll('.shell pre')].some((el) =>
          el.textContent.trim().endsWith(document.querySelector('#cwdButton').title),
        ),
      )
      console.log('PASS renamed session + pwd')
      await p.click('#changeFolder')
      await p.fill('#baseFolder', 'missing/새 폴더')
      await p.click('#confirmSession')
      await p.waitForFunction(() =>
        document.querySelector('#cwdButton').title.normalize().endsWith('/missing/새 폴더'),
      )
      await p.click('#master')
      await p.waitForSelector('#team>div')
      await p.fill('#input', '!echo MasterJob')
      await p.click('#team>div:first-child button:last-child')
      await p.waitForSelector('.agent pre:text("MasterJob")')
      await p.click('#team>div:first-child button:first-child')
      await p.waitForSelector('.shell pre:text("MasterJob")')
      console.log('PASS master dispatch')
      await p.fill('#input', '/fork')
      await p.click('#send')
      await p.waitForSelector('#sessions .chosen:text("Fork of")')
      await p.waitForSelector('.shell pre:text("MasterJob")')
      console.log('PASS private fork')
    }
    await p.click('#setup')
    await p.click('#providers button:has-text("Ollama")')
    await p.fill('#model', 'vibe-fixture')
    await p.uncheck('#advisorEnabled')
    await p.uncheck('#askBash')
    await p.click('#apply')
    await p.waitForFunction(() => document.querySelector('#status').textContent === 'Ollama · vibe-fixture')
    await p.click('#shell')
    await p.click('#addHost')
    await p.fill('#hostLabel', 'Build machine')
    await p.check('#starHost')
    await p.fill('#host', '127.0.0.1')
    await p.fill('#sshUser', 'dev')
    require('./mock-ssh.cjs').unref()
    await p.fill('#port', '18849')
    await p.click('#openHost')
    await p.waitForTimeout(750)
    await p.waitForSelector('#verifyHost:visible')
    await p.click('#approvePrompt')
    await p.waitForSelector('#rememberRow:visible')
    await p.fill('#sshSecret', 'test-only-42')
    await p.check('#rememberSSH')
    await p.click('#approvePrompt')
    const waitText = (text) =>
      p.waitForFunction(
        (t) =>
          document
            .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
            ?.textContent.includes(t),
        text,
      )
    await waitText('Welcome to disposable')
    await p.waitForSelector('#remotePath:text("/tmp/demo folder")')
    await p.click('#renameTab')
    await p.fill('#tabLabel', '한글 SSH')
    await p.click('#hostNameForm .primary')
    await p.click('#sshChoose')
    await p.selectOption('#sshFont', 'GalmuriMono11')
    await p.click('#sshSave')
    await p.click('#theme')
    await p.click('.terminalPanel:not([hidden]) .xterm-screen')
    await p.keyboard.insertText('안녕하세요 🌐')
    await waitText('한글 정상')
    const area = p.locator('.terminalPanel:not([hidden]) .xterm-helper-textarea')
    await area.focus()
    if (browser.browserType().name() === 'chromium') {
      const cdp = await ctx.newCDPSession(p)
      for (const text of ['한', '글', '中文', '日本語', '하이']) {
        for (const part of text === '하이'
          ? ['ㅎ', '하', '항', '하이']
          : [text[0] === '한' ? 'ㅎ' : text[0], text])
          await cdp.send('Input.imeSetComposition', {
            text: part,
            selectionStart: part.length,
            selectionEnd: part.length,
          })
        await cdp.send('Input.insertText', { text })
      }
    } else {
      await area.evaluate(async (el) => {
        for (const text of ['한', '글', '中文', '日本語', '하이']) {
          for (const [type, data] of [
            ['compositionstart', ''],
            ['compositionupdate', text[0]],
            ['compositionend', text],
          ]) {
            if (type === 'compositionend') el.value += text
            el.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }))
          }
          el.dispatchEvent(
            new InputEvent('input', {
              data: text,
              inputType: 'insertFromComposition',
              bubbles: true,
            }),
          )
          await new Promise((resolve) => setTimeout(resolve, 0))
        }
      })
    }
    await area.press('Space')
    // Verify replacement edits in the connected SSH panel, including a repeated
    // final input event. The mock server checks the exact bytes before accepting.
    await area.evaluate((el) => {
      const prefix = el.value
      for (const value of ['ㅎ', '하', '항', '하', '하이', '하이']) {
        el.value = prefix + value
        el.dispatchEvent(
          new InputEvent('input', {
            inputType: 'insertText',
            data: value.at(-1),
            bubbles: true,
          }),
        )
        const preview = el.closest('.xterm').querySelector('.composition-view.active')
        if (preview?.textContent !== value) throw Error('Incorrect SSH composition preview')
      }
    })
    await area.press('Space')
    await p.click('#toggleIME')
    await p.fill('#imeText', 'Español العربية हिन्दी 🌏')
    await p.click('#imeInsert')
    await waitText('Unicode OK')
    await p.click('#toggleIME')
    await area.focus()
    await p.keyboard.press('Enter')
    await p.waitForTimeout(200)
    await p.keyboard.insertText('sudo su')
    await p.keyboard.press('Enter')
    await p.click('#loginForSudo')
    await waitText('Approved login')
    await area.focus()
    await p.keyboard.type('a')
    await waitText('Verified input')
    await p.click('#favorites button:first-child')
    await p.waitForSelector('#approvePrompt:text("Use saved password")')
    await p.waitForTimeout(500)
    assert(!(await p.evaluate(() => JSON.stringify(localStorage))).includes('test-only-42'))
    assert.equal(await p.locator('.terminalPanel').count(), 2)
    await p.click('#approvePrompt')
    await waitText('Welcome to disposable')
    await p.click('#connections .chip:first-child')
    await waitText('Verified input')
    await p.waitForTimeout(600)
    assert(
      await p.evaluate(() =>
        [...document.querySelectorAll('.terminalPanel .xterm-rows')].every(
          (x) => getComputedStyle(x).color === 'rgb(22, 39, 56)',
        ),
      ),
    )
    console.log('PASS two simultaneous SSH connections, manual and approved local password fill')
    const other = await browser.newContext({
      ignoreHTTPSErrors: true,
      viewport: { width: 1200, height: 870 },
    })
    const q = await other.newPage()
    q.setDefaultTimeout(webkit ? 20000 : 8000)
    await q.goto('https://127.0.0.1:18845')
    await q.fill('#words', words)
    await q.click('#unlock')
    await q.waitForSelector('#ssh:visible')
    await q.waitForSelector('#connections .chip:has-text("한글 SSH")')
    assert.equal(await q.locator('#connections .chip').count(), 2)
    assert.equal(await q.locator('#favorites span').count(), 1)
    await q.waitForFunction(() =>
      document
        .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
        ?.textContent.includes('Welcome to disposable'),
    )
    // Private WebKit contexts can reject IndexedDB CryptoKey persistence.
    if (webkit) await q.waitForSelector('#vaultStatus:text("Vault unlocked")')
    else
      await q.waitForFunction(() =>
        Object.keys(localStorage).some((k) => k.startsWith('supercode.vault.cache.')),
      )
    assert(!(await q.evaluate(() => JSON.stringify(localStorage).includes('test-only-42'))))
    console.log('PASS cross device')
    await q.click('#expand')
    await q.waitForSelector('#ssh.expanded')
    await q.click('#assist')
    await q.click('#includeScreen')
    assert((await q.inputValue('#excerpt')).includes('Welcome to disposable'))
    await q.click('#closeAssist')
    assert((await q.locator('#pty').boundingBox()).height > 710)
    await q.click('#exitSSH')
    await q.waitForSelector('#ssh:not(.expanded)')
    for (let i = 0; i < 2; i++) {
      const side = await q.locator('aside').boundingBox()
      const panel = await q.locator('#ssh').boundingBox()
      const mode = await q.getAttribute('html', 'data-layout')
      assert(
        mode === 'vertical'
          ? side.y + side.height <= panel.y + 1
          : side.x + side.width <= panel.x + 1,
      )
      await q.click('#layout')
    }
    await q.setViewportSize({ width: 1920, height: 980 })
    if ((await q.getAttribute('html', 'data-layout')) !== 'horizontal') await q.click('#layout')
    const sidebar = await q.locator('aside').boundingBox()
    for (const id of ['chat', 'overview', 'shell']) {
      await q.click('#' + id)
      assert.deepStrictEqual(await q.locator('aside').boundingBox(), sidebar)
    }
    await q.waitForSelector('#ssh:visible')
    await q.waitForFunction(() =>
      document
        .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
        ?.textContent.includes('Verified input'),
    )
    console.log('PASS fullscreen, AI preview and fixed sidebar on wide screens')
    // The three rapid page switches queue writes. Reload only after SQLite
    // has acknowledged the visible page, or navigation can abort the last save.
    await q.evaluate(() => window.flushSSHView())
    assert.equal(await q.evaluate(async () => (await api('tabs')).page), 'shell')
    await q.reload()
    await q.waitForSelector('#desk')
    await q.waitForSelector('#ssh:visible')
    await q.waitForFunction(() =>
      document
        .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
        ?.textContent.includes('Verified input'),
    )
    await Promise.all([q.waitForEvent('domcontentloaded'), q.click('#logout')])
    await q.waitForSelector('#words')
    await q.fill('#words', words)
    await q.click('#unlock')
    await q.waitForSelector('#ssh:visible')
    await q.waitForFunction(() =>
      document
        .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
        ?.textContent.includes('Verified input'),
    )
    console.log('PASS reload vault and re-login')

    await q.click('#favorites button:first-child')
    await q.waitForSelector('#approvePrompt:text("Use saved password")')
    await q.click('#approvePrompt')
    await q.waitForFunction(() =>
      document
        .querySelector('.terminalPanel:not([hidden]) .xterm-rows')
        ?.textContent.includes('Welcome to disposable'),
    )
    await other.close()
    for (let i = 0; i < 2; i++) {
      p.once('dialog', (d) => d.accept())
      await p.click('#admin')
      await p.waitForSelector('#approvePrompt:text("Use saved password")')
      await p.click('#approvePrompt')
      if (!i) {
        await p.waitForSelector('#rememberRow:visible')
        await p.fill('#sshSecret', 'admin-only-42')
        await p.check('#rememberSSH')
      } else await p.waitForSelector('#approvePrompt:text("Approve sudo")')
      await p.click('#approvePrompt')
      await waitText('Admin verified')
    }
    console.log('PASS sudo')
    const phases = []
    let integrationInbox = false
    let inFlight = 0,
      parallel = 0
    const planner = require('node:http').createServer(async (req, res) => {
      if (req.url === '/api/tags')
        return res.end(JSON.stringify({ models: [{ name: 'vibe-fixture', size: 2000000 }] }))
      let raw = ''
      for await (const chunk of req) raw += chunk
      const body = JSON.parse(raw)
      let decision
      if (req.url === '/v1/responses') {
        const last = body.input.at(-1)?.type === 'function_call_output' ? body.input.at(-1) : null
        const answer = (text) => ({
          type: 'message',
          role: 'assistant',
          content: [{ type: 'output_text', text }],
        })
        let output
        if (!body.tools) {
          assert(/test passed|Demo output|AI-RUN|Hello, world!/.test(JSON.stringify(body.input)))
          phases.push('review')
          output = answer('DONE')
        } else if (last && /test passed|Demo output|AI-RUN|Hello, world!/.test(last.output)) {
          output = answer('Verified the project.')
        } else {
          const repair = last?.output.includes('fixture failed')
          const cargo = JSON.stringify(body.input.at(-1)).includes('run hello world in rust')
          const runProject = body.instructions.includes('Your assignment:\nrun\n') || body.instructions.endsWith('Your assignment:\nrun')
          const missing = JSON.stringify(body.input.at(-1)).includes('no Cargo.toml')
          if (cargo) {
            assert(body.instructions.includes('Master prompt:\n01: run hello world in rust'))
            assert(body.instructions.includes('Cargo.toml'))
            assert(body.instructions.includes('last_verified'))
            assert(!body.instructions.includes('private-ignored-marker'))
          }
          let command = body.instructions.includes('SUPERCODE_HANDOFF=') ? 'make export' : 'make test'
          if (body.instructions.includes('Integration check: Test node 2')) {
            integrationInbox = body.instructions.includes('"approved_results":[{"data":{"items":7},"source":1}]')
          }
          const quick = body.instructions.includes('Implement and run this Rust 2021 demo.')
          if (quick) {
            command = !last || last.output.includes('error[E0425]')
              ? 'printf demo > solution.rs && printf demo > main.rs && printf demo > Makefile'
              : 'make test && make'
          }
          else if (repair) command = 'make fix'
          else if (runProject) {
            assert(body.instructions.includes('Available launchers:'))
            command = JSON.stringify(body.input.at(-1)).includes('Run only.') ? './demo' : 'cargo test'
          }
          else if (cargo) command = 'cargo test'
          else if (missing) command = 'rustc hello.rs -o hello && ./hello'
          const phase = repair || command.includes('> solution.rs') ? 'edit' : 'verify'
          phases.push(phase)
          output = {
            type: 'function_call',
            name: 'bash',
            call_id: require('node:crypto').randomUUID(),
            arguments: JSON.stringify({
              phase,
              command,
            }),
          }
        }
        decision = { status: 'completed', usage: { input_tokens: 12, output_tokens: 4 }, output: [output] }
      } else {
        const item = JSON.parse(body.messages[1].content)
        if (item.slots) {
          for (const slot of item.slots) {
            assert.deepEqual(slot.project.markers, ['Cargo.toml'])
            assert.deepEqual(slot.project.tools, ['cargo'])
          }
          assert(!raw.includes('private-ignored-marker'))
        }
        const plan = item.slots
          ? {
              tasks: item.slots.map((s, i) => (i < 2 ? 'Test node ' + s.slot : null)),
            }
          : { source: '// ' + item.assignment + '\nfn main() {}' }
        if (item.goal === 'run') {
          assert(item.slots.every(s => s.history.length && s.history[0].task))
          plan.tasks = item.slots.map(s => s.history[0].previous_batch ? 'run' : null)
        }
        if (item.goal?.startsWith('Ordered checks')) {
          plan.tasks[2] = 'Test node 3'
          plan.integration = 2
          plan.handoffs = [[2, 1]]
        }
        decision = { prompt_eval_count: 8, eval_count: 2, message: { content: JSON.stringify(plan) } }
      }
      parallel = Math.max(++inFlight, parallel)
      assert.equal(body.stream, true)
      const output = decision.output?.[0]
      if (output) {
        res.setHeader('content-type', 'text/event-stream')
        const event = output.type === 'function_call'
          ? { type: 'response.function_call_arguments.delta', output_index: 0, delta: output.arguments }
          : { type: 'response.output_text.delta', delta: output.content[0].text }
        res.write('data: ' + JSON.stringify(event) + '\n\n')
      } else {
        res.setHeader('content-type', 'application/x-ndjson')
        res.write(JSON.stringify({ message: decision.message, done: false }) + '\n')
      }
      await new Promise((resolve) => setTimeout(resolve, 450))
      inFlight--
      if (output) {
        res.end('data: ' + JSON.stringify({ type: 'response.completed', response: decision }) + '\n\n')
      } else {
        res.end(JSON.stringify({ ...decision, message: { content: '' }, done: true }) + '\n')
      }
    })
    await new Promise((resolve) => planner.listen(18850, '127.0.0.1', resolve))
    try {
      await p.click('#vibeOpen')
      await p.waitForSelector('.vsNode')
      const nodes = p.locator('.vsNode')
      // Wait for the page transition and responsive toolbar before sampling Fit.
      await p.waitForTimeout(650)
      const rect = await nodes.first().boundingBox()
      assert(Math.abs(rect.width - rect.height) < 1)
      const master = await p.locator('.vsMaster').boundingBox()
      const board = await p.locator('#vibeView').boundingBox()
      if (board.width > board.height) {
        assert(master.x < rect.x)
        assert(Math.abs(master.y + master.height / 2 - board.y - board.height / 2) < 2)
      } else assert(Math.abs(master.x + master.width / 2 - board.x - board.width / 2) < 2)
      const initialScale = await p.innerText('#vibeScale')
      await p.click('#vibeGoal')
      await p.keyboard.insertText('01: hello')
      assert.equal(await p.inputValue('#vibeGoal'), '01: hello')
      assert.equal(await p.innerText('#vibeScale'), initialScale)
      await p.click('#vibeMasterZoom')
      const expanded = await p.innerText('#vibeScale')
      assert(parseInt(expanded) > parseInt(initialScale))
      assert(!(await p.evaluate(() => document.activeElement.id === 'vibeGoal')))
      await p.click('#vibeMasterZoom')
      assert.equal(await p.innerText('#vibeScale'), expanded)
      await p.click('#vibeGoal')
      await p.keyboard.press('End')
      await p.keyboard.insertText(' 한글')
      assert.equal(await p.inputValue('#vibeGoal'), '01: hello 한글')
      assert.equal(await p.innerText('#vibeScale'), expanded)
      await p.keyboard.press('Escape')
      assert.equal(await p.innerText('#vibeScale'), initialScale)
      await p.click('#vibeGoal')
      assert.equal(await p.locator('dialog[open]').count(), 0)
      assert(await p.evaluate(() => document.activeElement.id === 'vibeGoal'))
      console.log('PASS Master inline typing and independent title zoom')
      const prompt = 'write qsort in rust'
      await p.waitForSelector('#vibeRun:enabled')
      await p.evaluate(() => {
        window.masterTest = { fetch: window.fetch, goals: [] }
        window.fetch = (url, options) => {
          if (url === 'api' && options?.body) {
            const body = JSON.parse(options.body)
            if (body.action === 'vibe-start') {
              window.masterTest.goals.push(body.goal)
              return Promise.resolve(new Response('SSH test rejection', { status: 400 }))
            }
          }
          return window.masterTest.fetch.call(window, url, options)
        }
      })
      await p.fill('#vibeGoal', prompt)
      await p.press('#vibeGoal', 'Shift+Enter')
      assert.equal(await p.inputValue('#vibeGoal'), prompt + '\n')
      await p.fill('#vibeGoal', prompt)
      const lineBreak = composing => p.locator('#vibeGoal').evaluate((el, isComposing) =>
        el.dispatchEvent(new InputEvent('beforeinput', {
          bubbles: true, cancelable: true, inputType: 'insertLineBreak', isComposing,
        })), composing)
      assert.equal(await lineBreak(true), true)
      assert.equal(await lineBreak(false), false)
      await p.waitForFunction(() => !document.querySelector('#vibeRun').disabled)
      assert.deepEqual(await p.evaluate(() => {
        window.fetch = window.masterTest.fetch
        return window.masterTest.goals
      }), [prompt])
      assert.equal(await p.textContent('#vibeStatus'), 'SSH test rejection')
      assert.equal(await p.inputValue('#vibeGoal'), prompt)
      console.log('PASS Master line break submission, composition and rejected request feedback')
      assert(Math.abs(master.width - master.height) < 1)
      await p.evaluate(() => {
        window.sawWorkerFeed = false
        const observer = new MutationObserver(() => {
          if ([...document.querySelectorAll('.vsActivity')].some(el => /[0-9]+( chars|자)/.test(el.textContent))) {
            window.sawWorkerFeed = true
            observer.disconnect()
          }
        })
        observer.observe(document.getElementById('vibe'), { childList: true, subtree: true })
      })
      await p.fill('#vibeGoal', '두 노드를 골라 프로젝트를 검사하고 오류가 있으면 고쳐줘')
      await p.press('#vibeGoal', 'Enter')
      await p.waitForSelector('.vsMaster[data-progress="ai"] .vsProgress:visible')
      assert.equal(await p.locator('.vsNode.vsWaiting').count(), 0)
      assert.equal(await p.$eval('.vsMaster', el => getComputedStyle(el, '::before').animationName), 'vsScan')
      await p.waitForSelector('.vsReplay', { timeout: 8000 })
      await p.waitForSelector('#vibeStatus:text("2/2 verified")', { timeout: 20000 }).catch(async (e)=>{
        console.log('Worker diagnostics', await p.locator('.vsNode .xterm-rows').evaluateAll(
          rows => rows.slice(0, 2).map(r => r.textContent.slice(-300))))
        console.log("Status",await p.innerText('#vibeStatus'), phases)
        console.log(await p.evaluate(async ()=>(await api('vibe-status')).rows.map(r=>[r.state,r.step,r.preview?.exit])))
        throw e
      })
      assert.equal(phases.filter((s) => s === 'edit').length, 1)
      assert.equal(phases.filter((s) => s === 'verify').length, 3)
      assert.equal(phases.filter((s) => s === 'review').length, 2)
      assert.equal(parallel, 2)
      assert(await p.evaluate(() => window.sawWorkerFeed), 'no streamed worker progress')
      const shortcuts = p.locator('#workerStrip button')
      assert.equal(await shortcuts.count(), 2)
      assert.deepEqual(await shortcuts.allTextContents(), ['01', '02'])
      const gridScale = await p.innerText('#vibeScale')
      await shortcuts.first().click()
      assert((await p.innerText('#vibeScale')) !== gridScale)
      assert.equal(await p.locator('.vsTyping').count(), 0)
      await shortcuts.first().click()
      assert.equal(await p.innerText('#vibeScale'), gridScale)
      if (process.env.VIBE_SCREENSHOT) {
        await p.setViewportSize({ width: 1200, height: 940 })
        await p.waitForTimeout(700)
        await p.locator('#vibe').screenshot({ path: 'target/vibe-shell-preview/live.png' })
      }
      await p.click('.vsMaster')
      await p.fill('#vibeGoal', 'Cancel this batch')
      await p.click('#vibeRun')
      await p.click('#vibeStop')
      await p.waitForSelector('#vibeStatus:text("Stopped")')
      const report = await p.evaluate(() => api('vibe-status'))
      assert(report.rows.every((r) => r.state === 'interrupted'))

      await p.locator('.vsExpand').first().click()
      await p.waitForSelector('#ssh.expanded')
      assert(
        await p.evaluate(() => document.activeElement.classList.contains('xterm-helper-textarea')),
      )
      const oldCount = await p.locator('#connections .chip').count()
      await p.click('#duplicateTab')
      await p.waitForSelector('#approvePrompt:text("Use saved password")')
      await p.click('#approvePrompt')
      await waitText('Welcome to disposable')
      await p.click('#exitSSH')
      await p.waitForSelector('#vibe:visible')
      const ids = await nodes.evaluateAll((list) => list.map((n) => n.title))
      assert.equal(new Set(ids).size, oldCount + 1)
      const fillGrid = async (side) => {
        await p.click(side === 2 ? '#vibeTwo' : '#vibeThree')
        await p.locator('.vsSource').first().click()
        await p.waitForSelector('#vibePick', { state: 'hidden' })
        const list = await nodes.evaluateAll((items) => items.map((n) => n.dataset.id))
        assert.equal(new Set(list).size, side * side)
        return list
      }
      const four = await fillGrid(2)
      await p.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: {
            writeText: async (value) => {
              window.copiedGuid = value
            },
          },
        })
      })
      await p.locator('.vsPromptCopy').first().click()
      assert.equal(await p.evaluate(() => window.copiedGuid), (await p.locator('.vsPrevious').first().getAttribute('data-text')).slice(2))
      await p.click('header #copySession')
      assert((await p.evaluate(() => window.copiedGuid)).includes('YOU'))
      const masterRows = await savedHistory()
      assert.equal(masterRows[0].role, 'user')
      assert.equal(masterRows[0].content, (await p.locator('.vsPrevious').first().getAttribute('data-text')).slice(2))
      assert(masterRows.some(row => row.role === 'status'))
      console.log('PASS top bar text and JSONL exports in both modes')
      await p.locator('.vsCopy').first().click()
      assert.equal(await p.evaluate(() => window.copiedGuid.replaceAll('-', '')), four[0])
      await p.evaluate(() => {
        delete navigator.clipboard
        delete window.copiedGuid
      })
      await p.click('#vibeDirection')
      await p.waitForSelector('.vsArranging', {state:'detached'})
      const stack = await nodes.evaluateAll((list) => list.map((n) => n.getBoundingClientRect().x))
      assert.equal(new Set(stack).size, 1)
      await p.click('#vibeDirection')
      for (let i = 0; i < 3; i++) {
        await p.waitForSelector('.vsNode[data-state="Auth"]')
        await p.locator('.vsNode[data-state="Auth"]').first().click()
        await p.waitForSelector('#approvePrompt:text("Use saved password")')
        await p.click('#approvePrompt')
        await waitText('Welcome to disposable')
        await p.click('#exitSSH')
        await p.waitForSelector('#vibe:visible')
      }
      for (const stop of [true, false]) {
        await p.fill('#vibeGoal', 'Ordered checks on three nodes')
        await p.click('#vibeRun')
        await p.waitForSelector('.vsNode[data-phase="waiting"]')
        await p.waitForSelector('#workerStrip [data-phase="waiting"]')
        assert(await p.isVisible('.vsMeter'))
        assert(await p.evaluate(() => {
          const stop = document.querySelector('.vsAbort:not([hidden])')
          const screen = document.querySelector('.vsNode .vsDisplay')
          return stop.getBoundingClientRect().top >= screen.getBoundingClientRect().bottom
        }), 'Stop button overlaps terminal output')
        const waiting = await p.evaluate(() => api('vibe-status'))
        const first = waiting.rows.find(r => r.slot === 1)
        const next = waiting.rows.find(r => r.slot === 2)
        assert.equal(next.integration, true)
        assert.deepEqual(next.prerequisites, [1, 3])
        assert.equal(next.step, 0)
        if (stop) await p.evaluate(id => api('vibe-stop', { id }), first.id)
        if (!stop) {
          await p.waitForSelector('#vibeQuestion:visible')
          const receipt = await p.innerText('#vibeQuestion')
          assert(receipt.includes('node 01') && receipt.includes('node 02') && receipt.includes('"items":7'))
          assert(!receipt.includes('test passed'))
          await p.locator('#vibeQuestion button').last().click()
        }
        const deadline = Date.now() + 16000
        let finished
        do {
          await p.waitForTimeout(100)
          finished = await p.evaluate(() => api('vibe-status'))
          assert.equal(finished.batch, waiting.batch)
          if (finished.rows.some(r => [1, 3].includes(r.slot) && r.state !== 'verified')) {
            assert.equal(finished.rows.find(r => r.slot === 2).step, 0)
          }
        } while (finished.running && Date.now() < deadline)
        assert.equal(finished.running, false)
        assert(finished.usage.attempts > 0 && finished.usage.reported.tokens > 0)
        await p.waitForSelector('#tokenMeter:visible')
        await p.waitForFunction(({ local, cloud }) => {
          const label = document.querySelector('#tokenMeter').getAttribute('aria-label') || ''
          return /Latest batch|최근 배치/.test(label) &&
            label.includes(' ' + local.tokens + ' · ') &&
            label.includes(' ' + cloud.tokens)
        }, finished.usage.sources)
        assert.equal(finished.batch, waiting.batch)
        const result = finished.rows.find(r => r.slot === 2)
        assert.equal(result.state, stop ? 'blocked' : 'verified')
        assert.equal(finished.rows.find(r => r.slot === 3).state, 'verified')
        if (stop) {
          assert.equal(result.step, 0)
          await p.waitForSelector('.vsNode[data-phase="blocked"]')
          const reason = await nodes.nth(1).locator('.vsActivity').innerText()
          assert(reason.includes('01') && !reason.includes('03'))
          await p.waitForSelector('.vsJump:visible')
          assert((await p.innerText('.vsJump')).includes('01'))
          const before = await p.innerText('#vibeScale')
          await p.click('.vsJump')
          assert.notEqual(await p.innerText('#vibeScale'), before)
          await p.click('#vibeFit')
        } else {
          await p.waitForSelector('.vsJump', { state: 'hidden' })
          await p.waitForFunction(() => document.querySelector('.vsMeter > div').style.transform === 'scaleX(1)')
        }
        await p.waitForSelector('#vibeRun:enabled')
      }
      assert(integrationInbox, 'Approved output missing from integration context')
      console.log('PASS approved handoff and verified prerequisites with cancellation')
      await p.fill('#vibeGoal', '01: check routing\n02: check routing')
      await p.click('#vibeRun')
      await p.waitForFunction(
        async () => {
          const v = await api('vibe-status')
          return v.rows.length === 2 && v.rows.every((r) => r.state === 'verified')
        },
        null,
        { timeout: 16000 },
      )
      const routed = await p.evaluate(() => api('vibe-status'))
      assert.deepEqual(routed.rows.map((r) => r.id).sort(), four.slice(0, 2).sort())
      await p.waitForFunction(() => document.querySelectorAll('.vsNode[data-phase="verified"]').length === 2 &&
        document.querySelectorAll('.vsNode[data-phase]').length === 2)
      assert.equal(await p.locator('.vsNode[data-phase]').count(), 2)
      await p.waitForSelector('.vsProgress:visible, .vsWaiting', { state: 'hidden' })
      console.log('PASS explicit routing without idle workers')
      await p.fill('#vibeGoal', '01: check routing\n02: check routing')
      await p.click('#vibeRun')
      await p.waitForFunction(async () => {
        const v = await api('vibe-status')
        return v.running && v.rows.some(r => r.slot === 2 && r.state === 'thinking')
      })
      await p.evaluate(id => api('vibe-stop', { id }), four[1])
      await p.click('.vsRetry:visible')
      assert.equal(await p.inputValue('#vibeGoal'), '/retry 02')
      await p.click('#vibeRun')
      await p.waitForFunction(async id => {
        const v = await api('vibe-status')
        return !v.running && v.rows.length === 1 && v.rows[0].id === id && v.rows[0].state === 'verified'
      }, four[1], { timeout: 16000 })
      await p.selectOption('#vibeNotice', '')
      const retried = await p.evaluate(() => api('vibe-status'))
      console.log('PASS retry only interrupted node 02')
      await p.evaluate(async (ids) => {
        for (const id of ids) await api('disconnect', { id })
      }, four)
      await p.waitForFunction(
        () => document.querySelectorAll('.vsNode[data-state=Offline]').length === 4,
      )
      await nodes.nth(1).locator('small').click()
      const approveGridLogin = async () => {
        await p.waitForSelector('#approvePrompt:text("Use saved password")')
        assert(await p.isVisible('#vibe'))
        await p.click('#approvePrompt')
      }
      await approveGridLogin()
      await p.waitForFunction(
        () => document.querySelectorAll('.vsNode[data-state=Live]').length === 1,
      )
      const folders = () =>
        p.evaluate(async (ids) => {
          const { rows } = await api('tabs')
          return ids.map((id) => rows.find((row) => row.id === id).cwd)
        }, four)

      // Returning from SSH authentication must preserve Fit across viewport changes.
      const previousViewport = p.viewportSize()
      await p.setViewportSize({ width: 1440, height: 960 })
      await p.waitForFunction(() => {
        const board = document.getElementById('vibeView').getBoundingClientRect()
        const master = document.querySelector('.vsMaster').getBoundingClientRect()
        const last = [...document.querySelectorAll('.vsNode')].at(-1).getBoundingClientRect()
        return master.width > 260 && Math.abs(master.left + last.right - board.left - board.right) < 3
      })
      if (!process.env.UI_PREVIEW) await p.setViewportSize(previousViewport)
      else if ((await p.getAttribute('html', 'data-theme')) === 'light') await p.click('#theme')
      await p.click('#vibeQuick')
      for (let i = 0; i < 3; i++) {
        await p.waitForSelector('#sshPrompt[open]')
        assert.equal((await p.evaluate(() => api('vibe-status'))).batch, retried.batch)
        await approveGridLogin()
      }
      console.log('PASS Offline reconnect and Quick Start authentication before dispatch')
      await p.waitForSelector('.vsRain')
      assert.equal(await p.locator('.vsRain').count(), 4)
      if (process.env.VIBE_SCREENSHOT) {
        await p.waitForTimeout(640)
        await p.locator('#vibe').screenshot({ path: 'target/vibe-shell-preview/rain.png' })
      }
      await p.waitForSelector('.vsReplay', { timeout: 5000 })
      assert.equal(await p.locator('.vsGlow').count(), 0)
      const masterFont = await p
        .locator('#vibeGoal')
        .evaluate((el) => getComputedStyle(el).fontSize)
      assert.equal(masterFont, '10px')
      assert.equal(
        await p
          .locator('.vsReplay')
          .first()
          .evaluate((el) => getComputedStyle(el).fontSize),
        masterFont,
      )
      if (process.env.UI_PREVIEW) {
        await p.locator('#vibe').screenshot({ path: 'target/worker-grid.png' })
      }
      if (process.env.VIBE_SCREENSHOT) {
        await p.waitForTimeout(900)
        await p.locator('#vibe').screenshot({ path: 'target/vibe-shell-preview/quick.png' })
      }
      await p
        .waitForSelector('#vibeStatus:text("4/4 verified")', { timeout: 16000 })
        .catch(async (e) => {
          console.log(
            'Quick states',
            await p.evaluate(async () =>
              (await api('vibe-status')).rows.map((r) => [r.state, r.step, r.preview?.exit]),
            ),
          )
          throw e
        })
      const fullTerminalGrid = () => {
        const screens = [...document.querySelectorAll('.vsNode .xterm-screen')]
        return screens.length === 4 && screens.every((screen) => {
          const panel = screen.closest('.terminalPanel')
          return panel.closest('.vsTerminal').offsetLeft >= 9 && screen.offsetWidth >= panel.clientWidth * 0.85 &&
            screen.offsetWidth <= panel.clientWidth &&
            screen.offsetHeight >= panel.clientHeight * 0.85 &&
            screen.offsetHeight <= panel.clientHeight
        })
      }
      await p.waitForFunction(fullTerminalGrid, null, { timeout: 5000 })
      const paths = await folders()
      for (const [i, id] of four.entries()) {
        assert(paths[i].endsWith('/vibeshell/' + id))
        const tile = nodes.nth(i)
        await tile.locator('.vsHead small').evaluate((el) => el.closest('.vsNode').click())
        const pane = tile.locator('.vsTerminal')
        assert(await pane.isVisible())
        const bounds = await tile.boundingBox(),
          rect = await pane.boundingBox()
        assert(
          rect.x >= bounds.x &&
            rect.y >= bounds.y &&
            rect.x + rect.width <= bounds.x + bounds.width &&
            rect.y + rect.height <= bounds.y + bounds.height,
        )
        await p
          .waitForFunction(
            (i) =>
              document
                .querySelectorAll('.vsNode')
                [i].querySelector('.xterm-rows')
                ?.textContent.replace(/\s/g, '')
                .includes('Demooutput'),
            i,
          )
          .catch(async (e) => {
            console.log(
              'Fixture screen',
              i,
              (await pane.locator('.xterm-rows').textContent()).slice(-240),
            )
            throw e
          })
      }
      await p.waitForFunction(() =>
        [...document.querySelectorAll('.vsNode .xterm-rows')].every((rows,i) =>
          rows.textContent.replace(/\s/g, '').includes('0' + (i + 1) + '>maketest&&make') &&
          [...rows.children].some((line) => line.textContent.includes('All example assertions passed.'))),
        null, { timeout: 5000 })
      if (process.env.VIBE_SCREENSHOT) {
        const viewport = p.viewportSize()
        if ((await p.getAttribute('html', 'data-theme')) === 'light') await p.click('#theme')
        await p.setViewportSize({ width: 1080, height: 1760 })
        await p.click('#vibeFit')
        await p.waitForFunction(fullTerminalGrid)
        await p.waitForSelector('.vsNode[data-phase="verified"]')
        await p.locator('#vibeHistory').evaluate((el) => el.scrollTop = el.scrollHeight)
        await p.waitForTimeout(750)
        assert.equal(await p.locator('.vsTerminal:visible').count(), 4)
        await p.locator('#vibe').screenshot({ path: 'target/vibe-shell-preview/results.png' })
        await p.setViewportSize(viewport)
        await p.waitForFunction(() => document.querySelectorAll('.vsNode[data-phase=verified]').length === 4)
      }
      assert((await p.innerText('#vibeHistory')).includes('Node 1: MPSC'))
      console.log('PASS Quick Start project paths, retained output on click and Master history')
      assert.equal(parallel, 4)
      assert.equal(await p.locator('.vsNode[data-phase=verified]').count(), 4)
      // Leave a real partial command on node 02 while Master runs all four.
      await nodes.nth(1).click()
      await p.keyboard.type('ffffff')
      await p.waitForFunction(() => document.querySelector('.vsInline .xterm-rows')?.textContent.includes('pending-input'))
      const calls = phases.length
      await p.fill('#vibeGoal', 'run')
      await p.click('#vibeRun')
      await p.waitForFunction(async () => {
        const s = await api('vibe-status')
        return (
          !s.running &&
          s.rows.length === 4 &&
          s.rows.every(
            (r) =>
              r.preview?.command === './demo' &&
              r.preview.output === 'AI-RUN' &&
              r.state === 'verified',
          )
        )
      })
      await p.waitForFunction(
        () =>
          [...document.querySelectorAll('.vsNode .xterm-rows')].filter((el) =>
            el.textContent.replace(/\s/g, '').includes('AI-RUN'),
          ).length === 4,
        null,
        { timeout: 16000 },
      ).catch(async (error) => {
        console.log('Launch output', await p.locator('.vsNode .xterm-rows').evaluateAll((rows) => rows.map((r) => r.textContent.slice(-100))))
        throw error
      })
      assert.deepEqual(phases.slice(calls), Array(8).fill('verify'))
      await nodes.nth(1).click()
      await p.keyboard.type('-kept')
      await p.keyboard.press('Enter')
      await p.waitForFunction(() => document.querySelector('.vsInline .xterm-rows')?.textContent.includes('input-preserved'))
      console.log('PASS Master runs four with unfinished input on node 02, preserving the line')
      console.log('PASS Master run executes the AI-selected command and keeps the result on all nodes')
      // A new numbered prompt must not reuse the previous four-node batch.
      await p.fill('#vibeGoal', '01: bubble sort, 02: sliding window')
      await p.click('#vibeRun')
      await p.waitForSelector('#vibeStatus:text("2/2 verified")', { timeout: 20000 }).catch(async (e)=>{
        console.log('Worker diagnostics', await p.locator('.vsNode .xterm-rows').evaluateAll(
          rows => rows.slice(0, 2).map(r => r.textContent.slice(-300))))
        console.log("Status",await p.innerText('#vibeStatus'), phases)
        console.log(await p.evaluate(async ()=>(await api('vibe-status')).rows.map(r=>[r.state,r.step,r.preview?.exit])))
        throw e
      })
      const afterQuick = await p.evaluate(() => api('vibe-status'))
      assert.equal(afterQuick.rows.length, 2)
      for (const [i, assignment] of ['bubble sort', 'sliding window'].entries()) {
        assert.equal(afterQuick.rows.find((r) => r.id === four[i]).preview.assignment, assignment)
      }
      for (const i of [2, 3]) {
        assert.equal(await nodes.nth(i).getAttribute('data-phase'), null)
        assert.equal(await nodes.nth(i).locator('.vsReplay,.vsRain').count(), 0)
      }
      await p.fill('#vibeGoal', '01,02: run')
      await p.click('#vibeRun')
      await p.waitForSelector('.vsMaster[data-progress="nodes"] .vsProgress:visible')
      await p.waitForSelector('.vsNode.vsWaiting')
      assert.equal(await p.$eval('.vsMaster', el => getComputedStyle(el, '::before').animationName), 'none')
      assert.equal(await p.$eval('.vsNode.vsWaiting', el => getComputedStyle(el, '::before').animationName), 'vsScan')
      assert.equal(await nodes.nth(2).evaluate(el => el.classList.contains('vsWaiting')), false)
      assert.equal(await nodes.nth(3).evaluate(el => el.classList.contains('vsWaiting')), false)
      const explicitDeadline = Date.now() + 20000
      let explicit
      do {
        explicit = await p.evaluate(() => api('vibe-status'))
        if (explicit.batch !== afterQuick.batch && !explicit.running) break
        await p.waitForTimeout(100)
      } while (Date.now() < explicitDeadline)
      assert.notEqual(explicit.batch, afterQuick.batch)
      assert.deepEqual(explicit.rows.map(r => r.id).sort(), four.slice(0, 2).sort())
      if (explicit.rows.some(r => r.state !== 'verified')) {
        console.log('Grouped run diagnostics', await p.locator('.vsNode .xterm-rows').evaluateAll(
          rows => rows.slice(0, 2).map(r => r.textContent.slice(-300))))
      }
      assert.deepEqual(explicit.rows.map(r => [r.state, r.step, r.preview?.output]),
        Array(2).fill(['verified', 1, 'AI-RUN']))
      await p.waitForSelector('.vsProgress:visible, .vsWaiting', { state: 'hidden' })
      console.log('PASS grouped 01,02: run')
      await p.fill('#vibeGoal', 'run')
      await p.click('#vibeRun')
      // Both batches end at 2/2. Assert on the same snapshot that satisfied the wait.
      const deadline = Date.now() + 20000
      let pair
      do {
        pair = await p.evaluate(() => api('vibe-status'))
        pair.rows = pair.rows.filter(r => r.state !== 'idle')
        if (pair.batch !== explicit.batch && !pair.running &&
            pair.rows.length === 2 && pair.rows.every(r => r.state === 'verified')) break
        await p.waitForTimeout(100)
      } while (Date.now() < deadline)
      assert.notEqual(pair.batch, explicit.batch)
      assert.equal(pair.running, false)
      assert.deepEqual(pair.rows.map(r => r.id).sort(), four.slice(0, 2).sort())
      assert.deepEqual(pair.rows.map(r => [r.state, r.step, r.preview?.output]),
        Array(2).fill(['verified', 1, 'AI-RUN']))
      console.log('PASS Quick Start, run four, two numbered tasks, run two')
      await p.selectOption('#vibeNotice', four[0])
      await p.fill('#vibeGoal', 'run hello world in rust')
      await p.click('#vibeRun')
      await p.waitForSelector('#vibeStatus:text("1/1 verified")', { timeout: 16000 })
      const rustRun = await p.evaluate(() => api('vibe-status'))
      assert.equal(rustRun.rows.length, 1)
      assert.equal(rustRun.rows[0].id, four[0])
      await p.selectOption('#vibeNotice', '')
      assert.equal(rustRun.rows[0].preview.command, 'rustc hello.rs -o hello && ./hello')
      console.log('PASS AI selects rustc on node 01 after missing Cargo manifest')
      await p.click('#vibeHome')
      await p.waitForFunction(async (ids) => {
        const { rows } = await api('tabs')
        return ids.every((id) => rows.find((t) => t.id === id)?.cwd?.endsWith('/vibeshell/' + id))
      }, four)
      await p.waitForSelector('#vibeHome:enabled')
      console.log('PASS default folder and pwd for each GUID')
      const baseline = await p.innerText('#vibeScale')
      const head = nodes.nth(1).locator('.vsHead strong')
      await head.click()
      await p.waitForFunction(() => {
        const r = document.querySelector('.vsTyping').getBoundingClientRect()
        const v = document.querySelector('#vibeView').getBoundingClientRect()
        return (
          Math.abs(r.x + r.width / 2 - v.x - v.width / 2) < 1 &&
          Math.abs(r.y + r.height / 2 - v.y - v.height / 2) < 1
        )
      })
      assert.equal(await p.locator('.vsInline').getAttribute('data-id'), four[1])
      assert(
        await p.evaluate(() => document.activeElement.matches('.vsInline .xterm-helper-textarea')),
      )
      await head.click()
      assert.equal(await p.innerText('#vibeScale'), baseline)
      await p.click('#vibePlus')
      const zoom = await p.innerText('#vibeScale')
      await p.waitForFunction(fullTerminalGrid, null, { timeout: 5000 })
      await p.waitForFunction(async () => (await api('tabs')).layout.group?.length === 4)
      for (const i of [0, 1, 0]) {
        await nodes.nth(i).click()
        assert.equal(await p.locator('.vsInline').getAttribute('data-id'), four[i])
        assert(await p.isVisible('#vibe'))
        assert(
          await p.evaluate(() =>
            document.activeElement.matches('.vsInline .xterm-helper-textarea'),
          ),
        )
        assert.equal(
          await p.locator('.vsInline .xterm-rows').evaluate((el) => getComputedStyle(el).fontSize),
          masterFont,
        )
        await p.keyboard.type('inline-' + i + '-')
        await p.keyboard.insertText('하이')
        await p.keyboard.press('Enter')
        await p.waitForFunction(
          (i) => document.querySelector('.vsInline .xterm-rows')?.textContent.includes('OK-' + i),
          i,
        )
        assert(!(await p.locator('.vsInline .xterm-rows').textContent()).includes('OK-' + (1 - i)))
      }
      console.log('PASS inline terminal selection, Korean input and SSH routing')
      await p.keyboard.type('folder-update')
      await p.waitForSelector('#vibeMode[data-mode="local"]')
      await p.click('#vibeMode')
      await p.waitForSelector('#vibeModeInfo:visible')
      assert.equal(await p.locator('#vibeModeInfo section').count(), 3)
      await p.keyboard.press('Escape')
      await p.waitForSelector('#vibeModeInfo', { state: 'hidden' })
      assert(await p.isVisible('#vibe'))
      // After zooming in, the top row may be clipped by the toolbar.
      const dragTarget = nodes.nth(2)
      const beforeMove = await dragTarget.evaluate(el => [el.offsetLeft,el.offsetTop])
      const handle = await dragTarget.locator('.vsNumber').boundingBox()
      await p.mouse.move(handle.x + 4, handle.y + 4)
      await p.mouse.down()
      await p.mouse.move(handle.x + 25, handle.y + 24, { steps: 8 })
      await p.mouse.up()
      const moved = await dragTarget.evaluate(el => [el.offsetLeft, el.offsetTop])
      assert.notDeepEqual(moved, beforeMove)
      await p.evaluate(() => window.flushSSHView())
      assert.deepEqual((await p.evaluate(() => api('tabs'))).layout.positions[four[2]], moved)
      await p.click('#vibeScale')
      await p.waitForSelector('#vibe:visible')
      await p.evaluate(() => window.flushSSHView())
      await p.goto('about:blank')
      await p.waitForTimeout(1300)
      await p.goto('https://127.0.0.1:18845')
      await p.waitForSelector('#vibeTwo[aria-pressed=true]')
      const saved = await p.evaluate(() => api('tabs'))
      assert.deepEqual(saved.layout.positions[four[2]], moved)
      assert.deepEqual(await dragTarget.evaluate(el => [el.offsetLeft, el.offsetTop]), moved)
      assert.equal(saved.rows.find((t) => t.id === four[0]).cwd, '/tmp/after disconnect')
      assert.equal(Math.round(saved.layout.camera[2] * 100) + '%', zoom)
      assert.equal(await p.innerText('#vibeScale'), zoom)
      assert.deepEqual(await nodes.evaluateAll((list) => list.map((n) => n.dataset.id)), four)
      await p.waitForFunction(() =>
        document.querySelector('#vibeHistory').textContent.includes('Node 1: MPSC'),
      )
      await nodes.nth(2).click()
      await p.keyboard.type('sudo su')
      await p.keyboard.press('Enter')
      await p.waitForSelector('#approvePrompt:text("Approve sudo")')
      assert((await p.innerText('#sshIdentity')).includes('Node 03'))
      assert(!(await nodes.nth(2).textContent()).includes('Admin verified'))
      await p.click('#approvePrompt')
      await p.waitForFunction(() =>
        document.querySelectorAll('.vsNode')[2].textContent.includes('Admin verified'),
      )
      await p.click('#vibeArrange')
      await p.waitForSelector('.vsArranging', { state: 'attached' })
      await p.waitForSelector('.vsArranging', { state: 'detached' })
      assert.deepEqual(await dragTarget.evaluate(el => [el.offsetLeft, el.offsetTop]), beforeMove)
      await p.waitForFunction(async () => !Object.keys((await api('tabs')).layout.positions).length)
      let oldBatch = (await p.evaluate(() => api('vibe-status'))).batch
      await p.locator('.vsRecall').first().click()
      await p.click('.contextCancel')
      await p.fill('#vibeGoal', 'Edited draft')
      assert.equal((await p.evaluate(() => api('vibe-status'))).batch, oldBatch)
      await p.click('#vibeClear')
      await p.click('#vibeCancelClear')
      assert.equal(await p.inputValue('#vibeGoal'), 'Edited draft')
      await p.locator('.vsWorld > .vsNodeClear').nth(2).click()
      await p.click('#vibeConfirmClear')
      await p.waitForFunction(() => !document.querySelectorAll('.vsNode')[2].textContent.includes('Admin verified'))
      assert((await p.innerText('#vibeHistory')).includes('Node 1: MPSC'))
      const countBefore = await p.locator('.vsRecall').count()
      assert(countBefore > 1)
      const original = await p.locator('.vsPrevious').last().getAttribute('data-text')
      await p.locator('.vsRecall').last().click()
      await p.click('.contextConfirm')
      await p.waitForFunction(n=>document.querySelectorAll('.vsRecall').length===n-1,countBefore)
      assert.equal(await p.inputValue('#vibeGoal'),original.slice(2))
      oldBatch = (await p.evaluate(() => api('vibe-status'))).batch
      assert(oldBatch)
      console.log('PASS Master rewind and restore draft')
      await p.click('#vibeMasterClear')
      await p.click('#vibeConfirmClear')
      await p.waitForFunction(() => !document.querySelector('#vibeHistory').textContent)
      assert.equal((await p.evaluate(() => api('vibe-status'))).batch, oldBatch)
      await p.waitForSelector('#vibeClear:enabled')
      await p.click('#vibeClear')
      if (process.env.VIBE_SCREENSHOT) await p.screenshot({ path: 'target/vibe-shell-preview/confirm.png' })
      await p.click('#vibeConfirmClear')
      await p.waitForFunction(async () => !(await api('vibe-status')).batch)
      await p.waitForFunction(() => !document.querySelector('#vibeHistory').textContent)
      assert.equal(
        (await p.evaluate(() => api('tabs'))).rows.find((t) => t.id === four[0]).cwd,
        '/tmp/after disconnect',
      )
      assert.equal(await nodes.count(), 4)
      console.log('PASS grid sudo approval, restored Master history and CLEAR without losing cwd')
      const configured = await p.evaluate(() =>
        api('configure', { provider: 'codex-cli', model: 'default', key: '' }),
      )
      assert.equal(configured.active, 'codex-cli')
      await p.selectOption('#vibeNotice', four[1])
      await p.fill('#vibeGoal', 'Run make test for the CLI transport fixture')
      await p.click('#vibeRun')
      const cliDeadline = Date.now() + 16000
      let cliBatch
      do {
        await p.waitForTimeout(100)
        cliBatch = await p.evaluate(() => api('vibe-status'))
        if (!cliBatch.running && cliBatch.rows.some(r => r.state === 'verified')) break
      } while (Date.now() < cliDeadline)
      assert.equal(cliBatch.running, false)
      assert.deepEqual(cliBatch.rows.map(r => [r.id, r.state, r.preview?.command, r.preview?.output]),
        [[four[1], 'verified', 'make test', 'test passed']])
      await p.selectOption('#vibeNotice', '')
      await p.evaluate(() => api('configure', { provider: 'ollama', model: 'vibe-fixture', key: '' }))
      console.log('PASS Codex CLI tool call through Vibe Shell on selected mock SSH node')
      const nine = await fillGrid(3)
      assert.deepEqual(nine.slice(0, 4), four)
      assert.deepEqual(await fillGrid(3), nine)
      assert.deepEqual(await fillGrid(2), four)
      await p.click('#vibeAll')
      assert.equal(await nodes.count(), ids.length + 8)
      console.log('PASS Vibe Shell grid creation and GUID reuse')
      const getIds = () => p.evaluate(async () => (await api('tabs')).rows.map(t => t.id).sort())
      const allIds = await getIds()
      const removed = await nodes.last().getAttribute('data-id')
      const trash = p.locator('.vsWorld > .vsErase').last()
      await trash.click()
      await p.click('#vibeCancelClear')
      assert.deepEqual(await getIds(), allIds)
      await trash.click()
      await p.click('#vibeConfirmClear')
      await p.waitForFunction(id => !document.querySelector('.vsNode[data-id="' + id + '"]'), removed)
      assert.deepEqual(await getIds(), allIds.filter(id => id !== removed))
      console.log('PASS cancel and confirm single SSH node deletion')
      await p.click('#vibeExit')
      console.log('PASS Quick Start and SQLite grid restoration')
      console.log('PASS Vibe Shell grid, parallel dispatch, verification and duplication')
    } finally {
      planner.close()
    }

    p.once('dialog', (d) => d.accept())
    await p.click('#forget')
    await p.click('#vibeOpen')
    p.once('dialog', (d) => d.dismiss())
    await p.click('#vibeCloseAll')
    assert((await p.locator('.vsNode').count()) > 0)
    p.once('dialog', (d) => d.accept())
    await p.click('#vibeCloseAll')
    await p.waitForSelector('.vsNode', { state: 'detached', timeout: 15000 })
    assert.equal(await p.evaluate(async () => (await api('tabs')).rows.length), 0)
    console.log('PASS All Close confirmation and session removal')
    await p.click('#logout')
    await p.waitForSelector('#words')
    assert.equal(await p.evaluate(() => localStorage.getItem('supercode.login.v1')), null)
    assert.deepEqual(errors, [])
  } finally {
    await browser.close()
  }
})()
  .then(() => process.exit(0))
  .catch((e) => {
    console.error(e.stack)
    process.exit(1)
  })
