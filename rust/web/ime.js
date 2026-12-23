// Keep marked text local. Only committed input goes through xterm's onData.
export function bindIME(term) {
  const root = term.element,
    area = term.textarea,
    preview = root.querySelector('.composition-view')
  let pending = '',
    preedit = '',
    start = 0,
    x = 0,
    y = 0,
    expiry,
    composing = false
  let commitTimer,
    ended = null,
    imeKey = false
  const hangul = /^\p{Script=Hangul}+$/u
  let editStart = -1,
    edited = ''
  function listen(type, handler) {
    root.addEventListener(
      type,
      (event) => {
        if (event.target === area) handler(event)
      },
      true,
    )
  }
  function secretPrompt() {
    const b = term.buffer.active
    const line = b.getLine(b.baseY + b.cursorY)?.translateToString(false, 0, b.cursorX)
    return /(?:password|passphrase|암호|비밀번호|パスワード|密码|密碼|pin)\s*[:：]\s*$/iu.test(line)
  }
  function paint() {
    const active = (composing || !!edited) && !secretPrompt()
    preview.classList.toggle('active', active)
    preview.textContent = active ? pending + (composing ? preedit : edited) : ''
    if (!active) return
    // xterm positions its textarea at the cursor, including after SSH echo.
    const { left, top, lineHeight } = area.style
    Object.assign(preview.style, {
      left,
      top,
      lineHeight,
      fontFamily: term.options.fontFamily,
      fontSize: term.options.fontSize + 'px',
    })
  }
  function clear() {
    clearTimeout(expiry)
    pending = ''
    paint()
  }
  // Some Korean IMEs use repeated textarea edits instead of marked text.
  // Keep the editable range local so replacement and deletion are reversible.
  function finishEdit() {
    if (editStart < 0) return
    const text = edited
    editStart = -1
    edited = ''
    paint()
    if (text) term.input(text, true)
  }
  function flush() {
    if (ended === null) return
    clearTimeout(commitTimer)
    const marked = area.value.slice(start)
    // Chromium can move a final consonant to the next syllable after
    // compositionend. WebKit can instead leave only the initial jamo.
    const stale = /^[ㄱ-ㅎㅏ-ㅣ]$/u.test(marked) && /^[가-힣]+$/u.test(ended)
    const text = ended && (stale || !marked ? ended : marked)
    ended = null
    if (text) term.input(text, true)
  }
  listen('compositionstart', (event) => {
    event.stopPropagation()
    flush()
    finishEdit()
    composing = true
    start = area.value.length
    preedit = ''
    paint()
  })
  listen('compositionupdate', (event) => {
    event.stopPropagation()
    preedit = event.data
    paint()
  })
  listen('compositionend', (event) => {
    event.stopPropagation()
    if (!composing) return
    composing = false
    preedit = ''
    paint()
    ended = event.data || ''
    commitTimer = setTimeout(flush, 0)
  })
  for (const type of ['keydown', 'keypress', 'keyup'])
    listen(type, (event) => {
      if (type === 'keydown') imeKey = event.keyCode === 229
      // Some keydowns lack isComposing. xterm's 229 handler also schedules
      // a second textarea diff which can send the first jamo by itself.
      if (
        composing ||
        event.isComposing ||
        event.keyCode === 229 ||
        hangul.test(event.key) ||
        (edited && event.key === 'Backspace')
      )
        event.stopPropagation()
      else if (
        type === 'keydown' &&
        !['Shift', 'Alt', 'Meta', 'Control', 'CapsLock'].includes(event.key)
      ) {
        flush()
        finishEdit()
      }
      if (type === 'keyup') imeKey = false
    })
  listen('input', (event) => {
    if (composing || event.isComposing || event.inputType === 'insertCompositionText') {
      event.stopPropagation()
      // A single marked range can contain more than the latest syllable.
      const marked = area.value.slice(start)
      if (composing && marked.endsWith(preedit)) {
        preedit = marked
        paint()
      }
    } else if (
      ended !== null &&
      (event.inputType === 'insertFromComposition' || event.data === ended)
    ) {
      event.stopPropagation()
    } else if (
      (editStart >= 0 && event.inputType.startsWith('delete')) ||
      (hangul.test(event.data) && ['insertText', 'insertReplacementText'].includes(event.inputType))
    ) {
      event.stopPropagation()
      if (editStart < 0) editStart = Math.max(0, area.value.length - event.data.length)
      edited = area.value.slice(editStart)
      paint()
    } else if (
      event.data &&
      (editStart >= 0 || imeKey || /[^\x00-\x7f]/.test(event.data)) &&
      ['insertText', 'insertFromComposition', 'insertReplacementText'].includes(event.inputType)
    ) {
      event.stopPropagation()
      flush()
      finishEdit()
      term.input(event.data, true)
    }
  })
  listen('blur', () => {
    flush()
    finishEdit()
    composing = imeKey = false
    preedit = ''
    clear()
  })
  term.onData((text) => {
    if (!/^[\p{Script=Hangul}\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]+$/u.test(text))
      return clear()
    const b = term.buffer.active
    if (!pending) {
      if (secretPrompt()) return
      x = b.cursorX
      y = b.baseY + b.cursorY
    }
    // Bound the overlay even if the remote program never echoes.
    if (pending.length + text.length > 8) return clear()
    pending += text
    paint()
    clearTimeout(expiry)
    expiry = setTimeout(clear, 600)
  })
  term.onCursorMove(() => {
    if (!pending) return paint()
    const b = term.buffer.active
    if (y !== b.baseY + b.cursorY || b.cursorX < x) return clear()
    const echoed = b.getLine(y)?.translateToString(false, x, b.cursorX)
    if (!echoed || !pending.startsWith(echoed)) return clear()
    pending = pending.slice(echoed.length)
    x = b.cursorX
    paint()
  })
}
