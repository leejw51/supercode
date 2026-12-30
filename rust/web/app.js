'use strict'
const $ = (id) => document.getElementById(id)
const names = {
  openai: 'OpenAI',
  claude: 'Claude',
  grok: 'Grok',
  gemini: 'Gemini',
  ollama: 'Ollama',
  'codex-cli': 'Codex CLI',
  'claude-cli': 'Claude Code CLI',
  'grok-cli': 'Grok CLI',
}
let notes = {},
  noteTags = {},
  timer,
  activeProvider,
  activeSession,
  currentWallet,
  refreshId = 0,
  poll
// The session ledger is cumulative. Animate absolute readings, never add poll snapshots.
let meterKey,
  meterData,
  meterFrame,
  meterRequest = 0,
  meterShell = false
let meterValues = [0, 0, 0]
function clearMeter() {
  meterRequest++
  cancelAnimationFrame(meterFrame)
  meterKey = meterData = null
  meterValues = [0, 0, 0]
  $('tokenMeter').hidden = true
  $('meterRows').replaceChildren()
  $('meterDetails').close()
}
function meterDetails(data) {
  const ko = document.documentElement.lang === 'ko'
  $('meterHeading').textContent = meterShell
    ? ko
      ? '최근 배치 사용량'
      : 'Latest batch usage'
    : ko
      ? '세션 누적 사용량'
      : 'Session totals'
  const rows = $('meterRows')
  rows.replaceChildren()
  for (const [key, name] of [
    ['local', ko ? '로컬' : 'Local'],
    ['cloud', ko ? '클라우드' : 'Cloud'],
    ['unknown', ko ? '미분류' : 'Unclassified'],
  ]) {
    const info = data[key]
    if (!info || (key === 'unknown' && !info.calls)) continue
    const row = document.createElement('div')
    const num = (n) => (n == null ? '—' : n.toLocaleString())
    const title = document.createElement('strong')
    title.textContent =
      name + '   ' + num(info.tokens) + (info.partial ? '+' : '') + (ko ? ' 토큰' : ' tokens')
    const sub = document.createElement('small')
    sub.textContent =
      (ko ? '입력 ' : 'In ') +
      num(info.input) +
      (ko ? '  ·  출력 ' : '  ·  Out ') +
      num(info.output) +
      '  ·  ' +
      num(info.calls) +
      (ko ? '회 호출' : ' calls')
    row.append(title, sub)
    if (key === 'cloud' && info.usd != null && info.cost) {
      const est = document.createElement('small')
      est.textContent = (ko ? '추정 금액 · ' : 'Estimated · ') + info.cost
      row.append(est)
    }
    rows.append(row)
  }
}
$('meterClose').onclick = () => $('meterDetails').close()
$('tokenMeter').onclick = () => {
  if (!meterData) return
  meterDetails(meterData)
  $('meterDetails').showModal()
  window.slideIn($('meterDetails'))
}
function renderMeter(data, key) {
  if (!data?.local || !data.cloud || !activeSession) return
  const ko = document.documentElement.lang === 'ko'
  if (
    key === meterKey &&
    JSON.stringify(data) === JSON.stringify(meterData) &&
    $('meterLocal').textContent === (ko ? '로컬' : 'Local')
  )
    return
  const meter = $('tokenMeter')
  const price = data.cloud.usd
  const target = [data.local.tokens, data.cloud.tokens, price ?? 0]
  const from = meterValues
  const moving = key === meterKey && !matchMedia('(prefers-reduced-motion: reduce)').matches
  const previous = meterData
  meterKey = key
  meterData = data
  meter.hidden = false
  $('meterLocal').textContent = ko ? '로컬' : 'Local'
  $('meterCloud').textContent = ko ? '클라우드' : 'Cloud'
  $('meterPrice').hidden = price == null
  meter.title =
    (meterShell ? (ko ? '최근 배치' : 'Latest batch') : ko ? '현재 세션' : 'Current session') +
    (ko ? ' · 누적 토큰' : ' · Total tokens')
  meter.setAttribute(
    'aria-label',
    meter.title +
      ' · ' +
      $('meterLocal').textContent +
      ' ' +
      target[0] +
      ' · ' +
      $('meterCloud').textContent +
      ' ' +
      target[1] +
      (price == null ? '' : ' · ≈ $' + price.toFixed(5)),
  )
  if ($('meterDetails').open) meterDetails(data)
  const start = performance.now()
  const compact = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 })
  const nodes = [$('meterLocalCount'), $('meterCloudCount')]
  const stats = [data.local, data.cloud]
  const track = meter.querySelector('.meterTrack')
  track.hidden = !(target[0] + target[1]) || stats.some((s) => s.partial)
  if (moving)
    nodes.forEach((node, i) => {
      if (target[i] === from[i]) return
      node.parentElement.animate(
        [
          { transform: 'translateY(0)' },
          { transform: 'translateY(-2px)', filter: 'brightness(1.6)', offset: 0.34 },
          { transform: 'translateY(.7px)', offset: 0.65 },
          { transform: 'translateY(0)' },
        ],
        { duration: 690, easing: 'ease-in-out' },
      )
    })
  function draw(now) {
    const t = moving ? Math.min(1, Math.max(0, (now - start) / 700)) : 1
    const ease =
      t === 1 || t === 0 ? t : t < 0.5 ? 2 ** (20 * t - 10) / 2 : 1 - 2 ** (10 - 20 * t) / 2
    meterValues = target.map((n, i) =>
      i === 2 && previous?.cloud.usd == null ? n : from[i] + (n - from[i]) * ease,
    )
    nodes.forEach((node, i) => {
      const n = Math.round(meterValues[i])
      node.textContent =
        !n && stats[i].partial
          ? '—'
          : (n < 10000 ? n.toLocaleString() : compact.format(n)) + (stats[i].partial ? '+' : '')
    })
    if (price != null)
      $('meterPrice').textContent = '≈$' + meterValues[2].toFixed(price < 0.01 ? 5 : 3)
    const [local, cloud] = meterValues
    const share = local / (local + cloud || 1)
    const spring =
      t < 1
        ? Math.sin(t * 4 * Math.PI) *
          Math.exp(-5 * t) *
          (share - from[0] / (from[0] + from[1] || 1)) *
          0.16
        : 0
    track.firstElementChild.style.transform =
      'scaleX(' + Math.max(0, Math.min(1, share + spring)) + ')'
    if (t < 1) meterFrame = requestAnimationFrame(draw)
  }
  cancelAnimationFrame(meterFrame)
  draw(start)
}
async function updateMeter() {
  if (meterShell || !activeSession) return
  const ticket = ++meterRequest
  const key = activeProvider + '/' + activeSession
  if (meterKey !== key) $('tokenMeter').hidden = true
  try {
    const data = await api('session-usage', { session: activeSession, provider: activeProvider })
    if (ticket === meterRequest) renderMeter(data, key)
  } catch {
    if (ticket === meterRequest) clearMeter()
  }
}
window.shellMeter = (usage, batch) => {
  if (!meterShell) return
  if (!usage?.sources) {
    if (meterKey) clearMeter()
    return
  }
  renderMeter(usage.sources, 'shell/' + batch)
}
window.showAgentChoice = (host, question, submit) => {
  if (!question) {
    host.hidden = true
    host.replaceChildren()
    delete host.dataset.question
    return
  }
  if (host.dataset.question === question.id) return
  const title = document.createElement('strong')
  title.textContent =
    (question.worker ? '№ ' + String(question.worker).padStart(2, '0') + '  ·  ' : '') +
    question.question
  host.setAttribute('aria-label', title.textContent)
  host.replaceChildren(title)
  host.dataset.question = question.id
  question.choices.forEach((label, choice) => {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = label
    button.onclick = async () => {
      if (host.dataset.question !== question.id) return
      host.querySelectorAll('button').forEach((b) => (b.disabled = true))
      try {
        await submit({ question: question.id, choice })
        if (host.dataset.question === question.id) host.hidden = true
      } catch (err) {
        if (host.dataset.question === question.id) delete host.dataset.question
        warn(err)
      }
    }
    host.append(button)
  })
  host.hidden = false
}
const pendingRuns = new Set()
// Read only. Reconnects never resubmit the user's prompt.
window.watchAI = (fields, render, onEnd) => {
  const controller = new AbortController()
  const { signal } = controller
  let retry
  const connect = async () => {
    let delay = 400
    try {
      const response = await fetch('api', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ action: 'progress-stream', ...fields }),
        signal,
      })
      if ([401, 403, 404].includes(response.status)) return
      if (response.headers.get('content-type')?.startsWith('application/x-ndjson')) {
        const transport = response.headers.get('x-supercode-protocol')
        if (transport && !signal.aborted) $('protocol').textContent = transport
        const reader = response.body.getReader()
        const decoder = new TextDecoder()
        let pending = ''
        try {
          while (!signal.aborted) {
            const { done, value } = await reader.read()
            if (done || signal.aborted) break
            const lines = (pending + decoder.decode(value, { stream: true })).split('\n')
            pending = lines.pop()
            for (const line of lines) if (line) render(JSON.parse(line))
          }
        } finally {
          await reader.cancel().catch(() => {})
        }
      } else if (response.status !== 204) return
      if (!signal.aborted) onEnd?.()
    } catch {
      delay = 1500
    }
    if (!signal.aborted) retry = setTimeout(connect, delay)
  }
  connect()
  return () => {
    clearTimeout(retry)
    controller.abort()
  }
}
window.aiCaption = (item) => {
  const ko = document.documentElement.lang === 'ko'
  if (item?.phase === 'grok-start') return ko ? 'Grok CLI 시작 중' : 'Starting Grok CLI'
  if (item?.phase === 'grok-ready') return ko ? 'Grok CLI 응답 대기 중' : 'Waiting for Grok CLI'
  if (item?.phase === 'grok-thinking') return ko ? 'Grok CLI 답변 준비 중' : 'Grok CLI is preparing a reply'
  if (item?.phase === 'waiting') return ko ? 'AI 응답 대기 중' : 'Waiting for AI'
  if (item?.phase === 'connected') return ko ? 'AI 스트림 연결됨' : 'AI stream connected'
  if (item?.phase === 'retry') return ko ? 'AI 스트림 재연결 중' : 'Reconnecting to AI'
  if (item?.phase === 'tool' && !item.chars) return ko ? '작업 준비 중' : 'Preparing action'
  if (!item?.chars) return ''
  if (item.phase === 'cli') return 'CLI · ' + item.chars + ' B'
  const action = item.phase === 'tool'
    ? ko ? '코드 작성 중' : 'Preparing action'
    : ko ? '응답 중' : 'Responding'
  return action + ' · ' + item.chars + (ko ? '자' : ' chars')
}
const liveReply = document.createElement('div')
liveReply.id = 'liveReply'
liveReply.hidden = true
$('taskProgress').before(liveReply)
let stopCodingFeed
function clearCodingFeed() {
  stopCodingFeed?.()
  stopCodingFeed = null
  liveReply.hidden = true
  liveReply.textContent = ''
}
let progressTimer,
  progressVersion = 0
function showProgress(session, deferFeed = false) {
  clearCodingFeed()
  const version = ++progressVersion
  clearTimeout(progressTimer)
  $('bashApproval').hidden = true
  window.showAgentChoice($('codingQuestion'), null)
  $('workerControls').replaceChildren()
  window.taskKeys($('log'), $('send').disabled)
  if (!$('send').disabled) return
  const provider = activeProvider
  const current = () =>
    version === progressVersion && session === activeSession && $('send').disabled
  let draftRevision = 0, liveCaption = '', lastSeq = 0, lastUpdate = 0
  const renderCoding = (coding) => {
    if (!coding || (coding.seq && coding.seq <= lastSeq)) return
    if (coding.seq) lastSeq = coding.seq
    lastUpdate = performance.now()
    liveCaption = window.aiCaption(coding)
    if (coding.chars || coding.text || coding.phase === 'tool') window.typingBurst(liveCaption)
    if (liveCaption) $('taskStatus').textContent = liveCaption
    liveReply.hidden = !coding.text
    liveReply.textContent = coding.text || ''
    liveReply.scrollTop = liveReply.scrollHeight
  }
  const subscribe = (onEnd) => {
    if (!current()) return
    stopCodingFeed = window.watchAI({ session, provider }, ({ coding, draft }) => {
      if (!current()) return
      if (draft !== undefined) draftRevision++
      if (draft) window.showCode($('log'), draft)
      else if (draft === null) window.stopCode()
      renderCoding(coding)
    }, onEnd)
  }
  if (!deferFeed) subscribe()
  let lastMeter = 0,
    waitingStep,
    waitingSince
  const update = async () => {
    if (!current()) return
    if (performance.now() - lastMeter > 1800) {
      lastMeter = performance.now()
      updateMeter()
    }
    let delay = 550
    try {
      const revision = draftRevision
      const status = await api('progress', { session, provider })
      if (current()) {
        const controls = $('workerControls')
        const workers = status.workers || []
        const key = JSON.stringify(workers)
        if (controls.dataset.state !== key || controls.childElementCount !== workers.length) {
          controls.dataset.state = key
          controls.replaceChildren(
            ...workers.map((worker) => {
              const button = document.createElement('button')
              button.textContent =
                (worker.cancelling ? 'Stopping' : 'Stop') + ' worker ' + worker.number
              button.disabled = worker.cancelling
              button.onclick = async () => {
                if (!current()) return
                button.disabled = true
                try {
                  await api('cancel-worker', { session, provider, worker: worker.id })
                } catch (e) {
                  button.disabled = false
                  warn(e)
                }
              }
              return button
            }),
          )
        }
        window.showAgentChoice($('codingQuestion'), status.question, (answer) =>
          api('answer-question', { session, provider, ...answer }),
        )
        const gate = $('bashApproval')
        const approval = status.approval
        gate.hidden = !approval
        if (approval) {
          $('approvalTitle').textContent =
            (approval.worker ? 'Worker ' + approval.worker + ' · ' : '') + 'Run this Bash command?'
          if (approval.command.startsWith('Allow one Playwright run?'))
            $('approvalTitle').textContent =
              document.documentElement.lang === 'ko'
                ? '이번 한 번만 Playwright 실행을 허용할까요?'
                : 'Allow Playwright once?'
          $('approvalCommand').textContent = approval.command
          const decide = async (allow) => {
            if (!current()) return
            gate.hidden = true
            try {
              await api('approve-bash', { session, provider, approval: approval.id, allow })
            } catch (e) {
              warn(e)
            }
          }
          $('allowBash').onclick = () => decide(true)
          $('denyBash').onclick = () => decide(false)
        }
      }
      if (current()) {
        renderCoding(status.coding)
        const label = status.label || ''
        const ko = document.documentElement.lang === 'ko'
        const step = /^💻 Waiting for Glimmer · step (\d+)$/.exec(label)?.[1]
        const bash = /^Bash (\d+)s\b/.exec(label)?.[1]
        if (step !== waitingStep) {
          waitingStep = step
          waitingSince = performance.now()
        }
        // Never mirror raw model text or Bash output in the status bar.
        let statusText = ko ? '작업 중…' : 'Working…'
        if (step) {
          const seconds = Math.floor((performance.now() - waitingSince) / 1000)
          statusText = ko
            ? `Glimmer 응답 대기 · ${step}단계 · ${seconds}초`
            : `Glimmer · step ${step} · waiting ${seconds}s`
        } else if (bash) {
          statusText = ko ? `Bash 실행 중 · ${bash}초` : `Running Bash · ${bash}s`
        } else if (label === 'Running Bash' || label === 'Cancelling…') {
          statusText = label
        } else if (label.startsWith('Preparing Bash')) {
          statusText = ko ? '코드 작성 중…' : 'Writing…'
        } else if (label === '✅ Checking the result against your request') {
          statusText = ko ? '결과 확인 중…' : 'Checking results…'
        }
        const planning = !status.approval && !status.question && (
          step || label.includes('Planning the next step') || label === 'Reconnecting to provider' ||
          label === 'Waiting' || label.startsWith('Preparing Bash') || !label
        )
        const live = planning && liveCaption
        $('taskStatus').textContent = live || statusText
        const idle = Math.floor((performance.now() - lastUpdate) / 1000)
        const dockStatus = live && idle >= 2
          ? (ko ? `마지막 수신 후 ${idle}초` : `Last update ${idle}s ago`)
          : live || planning
        window.taskKeys($('log'), true, status.timeline?.steps?.at(-1), dockStatus)
        window.showSteps($('log'), status.timeline)
        const preview = status.source || (!status.timeline?.patches?.length && status.timeline?.preview)
        if (revision === draftRevision) {
          if (preview) window.showCode($('log'), preview)
          else if (status.timeline?.patches?.length) window.stopCode()
        }
        delay = label.startsWith('Preparing Bash') ? 160 : 550
      }
    } catch {
      /* A transient status error must not stop a running task. */
    }
    if (current()) progressTimer = setTimeout(update, delay)
  }
  progressTimer = setTimeout(update, 150)
  return subscribe
}
async function cancelTask() {
  if (!$('send').disabled || !activeSession) return
  const session = activeSession
  $('taskStatus').textContent = 'Cancelling…'
  try {
    const status = await api('cancel', { session, provider: activeProvider })
    if (!status.busy && session === activeSession) await refresh(session)
  } catch (e) {
    warn(e)
  }
}
$('cancelTask').onclick = cancelTask
$('steerTask').onclick = async () => {
  const session = activeSession
  const input = $('input').value
  if (!input.trim() || attachments.length) return warn(Error('Type a text-only update first.'))
  $('steerTask').disabled = true
  try {
    await api('steer', { session, provider: activeProvider, input })
    if (session === activeSession) {
      if ($('input').value === input) {
        $('input').value = ''
        window.saveDraft()
      }
      row('user', input)
      $('taskStatus').textContent = 'Update saved'
    }
  } catch (e) {
    warn(e)
  } finally {
    $('steerTask').disabled = false
  }
}
document.addEventListener(
  'keydown',
  (e) => {
    if (
      !$('send').disabled ||
      $('console').hidden ||
      $('desk').hidden ||
      document.querySelector('dialog[open]') ||
      !e.ctrlKey ||
      e.altKey ||
      e.metaKey ||
      e.shiftKey ||
      e.isComposing ||
      !['KeyC', 'KeyZ'].includes(e.code)
    )
      return
    e.preventDefault()
    if (!e.repeat) cancelTask()
  },
  true,
)

function warn(error) {
  if ($('upload').open) {
    $('uploadError').textContent = error.message
    return
  }
  $('alert').textContent = error.message
  $('alert').hidden = false
  clearTimeout(timer)
  timer = setTimeout(() => ($('alert').hidden = true), 5000)
}
async function api(action, fields = {}) {
  const response = await window.consoleApi.request(
    JSON.stringify({ action, consoleId: activeSession, ...fields }),
  )
  if (response.status === 401) {
    if (action !== 'login') await locked()
    throw Error('Sign-in required. Check your wallet and setup code.')
  }
  if (response.status === 409) throw Error('The agent is busy. Try again shortly.')
  if (response.status === 403) throw Error('Origin mismatch. Check SUPERCODE_ORIGIN.')
  if (!response.ok) throw Error((await response.text()) || 'Request failed.')
  return response.json()
}
async function locked() {
  clearCodingFeed()
  window.taskKeys($('log'), false)
  window.stopCode()
  clearTimeout(poll)
  refreshId++
  meterShell = false
  clearMeter()
  activeSession = null
  currentWallet = null
  $('secret').value = ''
  window.consoleApi.events([])
  window.consoleApi.sessions(0, [])
  $('tiles').replaceChildren()
  window.lockVault()
  window.closeSSH?.()
  document.querySelectorAll('dialog[open]').forEach((d) => d.close())
  $('desk').hidden = $('logout').hidden = true
  $('login').hidden = false
  $('status').title = ''
  $('status').textContent = 'Private workspace'
  const { setup } = await api('challenge')
  const ko = document.documentElement.lang === 'ko'
  $('rememberHelp').textContent = ko
    ? '로그아웃할 때까지 이 브라우저에 복구 문구를 암호화해 저장하고 자동 로그인합니다. 개인 기기에서만 사용하세요.'
    : 'This browser saves your encrypted phrase and signs in automatically until you sign out. Use only on a private device.'
  $('pair').hidden = !setup
  $('generate').hidden = !setup
  $('welcome').textContent = setup ? 'Set up owner access' : 'Unlock workspace'
  $('intro').textContent = setup
    ? 'Register your signing keys for this server.'
    : 'Sign a one-time challenge on this device.'
}
function recordingLink(container, path) {
  const ko = document.documentElement.lang === 'ko'
  const link = document.createElement('a')
  link.href = path
  link.target = '_blank'
  link.rel = 'noopener noreferrer'
  link.textContent = ko ? '▶ MP4 재생' : '▶ Watch MP4'
  link.style.color = 'inherit'
  container.append(link)
  if ($('logout').hidden || !navigator.clipboard) return
  const copy = document.createElement('button')
  const label = ko ? '링크 복사' : 'Copy link'
  copy.textContent = label
  copy.title = ko ? '동일 계정 로그인 필요' : 'Requires sign-in as the same owner'
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(link.href)
      copy.textContent = ko ? '복사됨 ✓' : 'Copied ✓'
      setTimeout(() => (copy.textContent = label), 1800)
    } catch (e) {
      warn(e)
    }
  }
  container.append(copy)
}
window.copyContext = async (button, value) => {
  if (!value) return
  if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(value)
  else {
    const field = document.createElement('textarea')
    field.value = value
    document.body.append(field)
    field.select()
    try {
      if (!document.execCommand('copy')) throw Error('Clipboard unavailable')
    } finally {
      field.remove()
    }
  }
  button.classList.add('copied')
  setTimeout(() => button.classList.remove('copied'), 1200)
}

window.confirmContext = (editing, scope, preview) =>
  new Promise((resolve) => {
    const ko = document.documentElement.lang === 'ko'
    const dialog = document.createElement('dialog')
    dialog.className = 'contextDialog'
    const title = document.createElement('h2')
    title.id = 'contextTitle'
    dialog.setAttribute('aria-labelledby', title.id)
    title.textContent = editing
      ? ko
        ? '이 질문부터 다시 시작할까요?'
        : 'Edit from here?'
      : ko
        ? '기록을 삭제할까요?'
        : 'Remove from context?'
    const quote = document.createElement('pre')
    quote.textContent = String(preview || '').slice(0, 240)
    const description = document.createElement('p')
    description.textContent =
      (editing
        ? ko
          ? '이 질문과 이후 대화를 삭제하고 원문을 입력창에 복원합니다. 작성 중인 초안은 교체됩니다.'
          : 'This prompt and all later turns will be removed. The original prompt will replace your draft.'
        : {
            master: ko
              ? '이 작업과 연결된 노드 대화를 삭제합니다.'
              : 'Remove this Master turn and its node context.',
            tool: ko
              ? '명령과 출력이 함께 삭제됩니다.'
              : 'The command and its output will be removed together.',
            message: ko ? '이 메시지만 삭제합니다.' : 'Only this message will be removed.',
          }[scope]) +
      (ko ? ' 프로젝트 파일은 그대로 유지됩니다.' : ' Project files stay unchanged.')
    const actions = document.createElement('div')
    actions.className = 'row'
    const cancel = document.createElement('button')
    cancel.className = 'contextCancel'
    cancel.textContent = ko ? '취소' : 'Cancel'
    cancel.onclick = () => dialog.close()
    const apply = document.createElement('button')
    apply.className = 'contextConfirm'
    apply.textContent = editing ? (ko ? '수정하기' : 'Edit from here') : ko ? '삭제' : 'Remove'
    apply.onclick = () => dialog.close('yes')
    actions.append(cancel, apply)
    dialog.append(title, quote, description, actions)
    dialog.onclose = () => {
      dialog.remove()
      resolve(dialog.returnValue === 'yes')
    }
    document.body.append(dialog)
    dialog.showModal()
  })

async function reviseMessage(ref, editing) {
  const { session, provider, index, revision, body, images, kind } = ref
  const current = () => session === activeSession && provider === activeProvider
  if (
    !(await window.confirmContext(
      editing,
      ['command', 'shell'].includes(kind) ? 'tool' : 'message',
      body,
    ))
  )
    return
  if (!current() || pendingRuns.has(session)) return
  await api('revise-context', {
    session,
    provider,
    index,
    revision,
    operation: editing ? 'rewind' : 'remove',
  })
  if (!current()) return
  if (editing) {
    $('input').value = body
    attachments = images.slice()
    thumbnails()
    $('input').focus()
  }
  await refresh(session)
}

function row(kind, body, images = [], ref, turn) {
  const el = document.createElement('article'),
    title = document.createElement('div'),
    text = document.createElement('pre')
  el.className = kind
  title.className = 'who'
  title.textContent = { user: 'YOU', shell: 'OUTPUT', command: 'BASH', agent: 'SUPERCODE' }[kind]
  text.textContent = body || 'No output'
  el.historyItem = { role: kind, content: String(body ?? '') }
  if (ref) {
    const actions = document.createElement('div')
    actions.className = 'contextActions'
    const ko = document.documentElement.lang === 'ko'
    function add(name, label, handler) {
      const button = document.createElement('button')
      button.className = name
      button.textContent = label
      button.onclick = () => handler(button).catch(warn)
      actions.append(button)
    }
    add('contextCopy', ko ? '복사' : 'Copy', (button) => window.copyContext(button, body))
    if (turn)
      add(
        'contextEdit',
        ref === turn ? (ko ? '수정' : 'Edit') : ko ? '질문 수정' : 'Edit prompt',
        () => reviseMessage(turn, true),
      )
    add('contextRemove', ko ? '삭제' : 'Remove', () => reviseMessage(ref, false))
    el.append(actions)
  }
  el.append(title, text)
  for (const url of images) {
    const image = new Image()
    image.src = url
    image.alt = 'Attached image'
    el.append(image)
  }
  $('introPanel')?.remove()
  $('log').append(el)
  $('log').scrollTop = $('log').scrollHeight
}
function edit(name = '') {
  $('name').value = name
  $('body').value = notes[name] || ''
  $('noteTags').value = Object.hasOwn(noteTags, name) ? noteTags[name] : ''
  $('remove').hidden = !Object.hasOwn(notes, name)
}
let serverTimer
function showServer(server) {
  clearTimeout(serverTimer)
  $('projectServer')?.remove()
  if (!server) return
  const target = { session: activeSession, provider: activeProvider }
  const ko = document.documentElement.lang === 'ko'
  const panel = document.createElement('div')
  panel.id = 'projectServer'
  const restart = document.createElement('button')
  restart.textContent = ko ? '재시작' : 'Restart'
  restart.title = ko
    ? '같은 폴더와 명령으로 프로젝트 서버 재시작'
    : 'Restart this project with the same command and folder'
  const controls = { ...target, serverInstance: server.instance }
  const label = document.createElement('strong')
  const logs = document.createElement('button')
  const stop = document.createElement('button')
  const output = document.createElement('pre')
  output.hidden = true
  logs.textContent = ko ? '로그' : 'Logs'
  stop.textContent = ko ? '중지' : 'Stop'
  panel.append(label, logs, restart, stop, output)
  const log = $('log')
  log.append(panel)
  log.scrollTop = log.scrollHeight
  const current = () =>
    panel.isConnected && target.session === activeSession && target.provider === activeProvider
  function update(info) {
    if (!info) return panel.remove()
    if (info.instance !== server.instance) return showServer(info)
    const running = info.exit == null
    label.textContent =
      (running ? '● ' : '○ ') +
      (ko ? '서버' : 'Server') +
      ' · ' +
      info.port +
      (running ? '' : (ko ? ' · 종료 ' : ' · Exit ') + info.exit)
    if (!running) stop.textContent = ko ? '닫기' : 'Dismiss'
    if (running)
      serverTimer = setTimeout(async () => {
        if (!current()) return
        try {
          const data = await api('server-status', target)
          if (current()) update(data.busy ? info : data.server)
        } catch (e) {
          if (current()) warn(e)
        }
      }, 4000)
  }
  update(server)
  logs.onclick = async () => {
    if (!output.hidden) return (output.hidden = true)
    try {
      const data = await api('run', { ...controls, input: '/server logs' })
      if (!current()) return
      output.textContent = data.output
      output.hidden = false
      output.scrollTop = output.scrollHeight
      log.scrollTop = log.scrollHeight
    } catch (e) {
      warn(e)
    }
  }
  restart.onclick = async () => {
    clearTimeout(serverTimer)
    restart.disabled = stop.disabled = logs.disabled = true
    panel.setAttribute('aria-busy', 'true')
    restart.textContent = ko ? '재시작 중…' : 'Restarting…'
    try {
      const result = await api('run', { ...controls, input: '/server restart' })
      if (current()) {
        await refresh(target.session)
        if (activeSession === target.session && activeProvider === target.provider)
          row('agent', result.output)
      }
    } catch (e) {
      if (current()) await refresh(target.session).catch(warn)
      warn(e)
    }
  }
  stop.onclick = async () => {
    restart.disabled = stop.disabled = logs.disabled = true
    try {
      await api('run', { ...controls, input: '/server stop' })
      if (current()) panel.remove()
    } catch (e) {
      restart.disabled = stop.disabled = logs.disabled = false
      warn(e)
    }
  }
}
async function pollSession() {
  const session = activeSession
  const ticket = refreshId + 1
  try {
    await refresh(session)
  } catch (e) {
    if (ticket !== refreshId || session !== activeSession) return
    if (!(e instanceof TypeError)) return warn(e)
    $('taskStatus').textContent = 'Reconnecting…'
    poll = setTimeout(pollSession, 2000)
  }
}
async function refresh(session = activeSession) {
  const ticket = ++refreshId
  clearTimeout(poll)
  const data = await api('state', session ? { session, provider: activeProvider } : {})
  if (ticket !== refreshId) return
  if (!data.desktop) await window.resumeVault(data.wallet, data.vaultSession)
  if (ticket !== refreshId) return
  const restore = currentWallet !== data.wallet && (await window.openSSH(data.wallet).catch(warn))
  if (ticket !== refreshId) return
  currentWallet = data.wallet
  const changed = activeSession !== data.active || activeProvider !== data.provider
  activeSession = data.active
  activeProvider = data.provider
  if (changed) {
    window.stopDust?.()
    window.stopCode()
  }
  if (changed && !$('dashboard').hidden) watchUsage()
  updateMeter()
  renderSessions(data)
  renderTeam(data)
  if (data.busy || data.sessions.some((item) => item.busy)) poll = setTimeout(pollSession, 2000)
  $('desk').hidden = false
  $('logout').hidden = data.desktop
  $('login').hidden = true
  if (restore) {
    tab(restore, false)
    if (restore === 'shell') window.showSSH()
  }
  $('status').textContent = [names[data.provider], data.model].filter(Boolean).join(' · ')
  $('status').title = $('status').textContent
  $('status').dataset.aiMode = data.aiMode || ''
  $('cwdButton').textContent = data.cwd
  $('cwdButton').title = data.cwd
  $('modelQuick').textContent = data.model + '  ⌄'
  await window.workspace(data.cwd, data.provider, data.wallet, data.active)
  if (ticket !== refreshId) return
  if (!data.busy || changed || !$('log').querySelector('.liveCode,.workFeed.live')) {
    window.stopCode()
    $('log').replaceChildren()
    if (data.busy) row('agent', 'Working…')
    else if (!data.rows.length) window.welcomePanel()
    let turn
    for (const [kind, body, images = [], index] of data.rows) {
      const ref = data.busy
        ? null
        : {
            kind,
            body,
            images,
            index,
            provider: data.provider,
            session: data.active,
            revision: data.revision,
          }
      if (kind === 'user') turn = ref
      row(kind, body, images, ref, turn)
    }
  }
  showServer(data.server)
  notes = data.notes
  noteTags = data.noteTags || {}
  renderNotes()
  return data
}
$('noteSearch').oninput = renderNotes
function renderNotes() {
  const q = $('noteSearch').value.trim().toLowerCase()
  $('list').replaceChildren()
  for (const name of ['', ...Object.keys(notes)]) {
    const button = document.createElement('button')
    if (name && q && ![name, notes[name], noteTags[name]].join(' ').toLowerCase().includes(q))
      continue
    button.textContent = name ? [name, noteTags[name]].filter(Boolean).join('  ') : '+ New note'
    button.onclick = () => edit(name)
    $('list').append(button)
  }
}
function bind(id, handler) {
  $(id).onclick = async () => {
    $(id).disabled = true
    try {
      await handler()
    } catch (e) {
      warn(e)
    } finally {
      $(id).disabled = false
    }
  }
}
bind('generate', () => {
  $('backup').hidden = false
  $('generate').hidden = true
  $('phrase').textContent = $('words').value = window.newWallet()
})
async function signIn(words, automatic = false) {
  const { challenge, setup } = await api('challenge')
  if (automatic && setup) return
  let signed, material
  const receiveVault = (address, key) => {
    material = { address, key }
  }
  if (automatic) {
    signed = await window.signRemembered(challenge, receiveVault)
    if (!signed) return
  } else {
    try {
      signed = window.sign(words, challenge, receiveVault)
    } finally {
      $('words').value = ''
    }
  }
  try {
    await api('login', { ...signed, code: automatic ? '' : $('code').value })
    window.stageVault(material)
  } catch (e) {
    material.key.fill(0)
    throw e
  }
  if (!automatic) {
    try {
      window.forgetLogin()
      await window.rememberWallet(words)
    } catch {
      warn(Error('Browser storage unavailable. This login was not saved.'))
    }
  }
  $('code').value = ''
  $('phrase').textContent = ''
  $('backup').hidden = true
  await refresh()
  edit()
  if (!automatic) window.celebrate($('status'))
}
bind('unlock', () => signIn($('words').value))
bind('logout', async () => {
  try {
    window.forgetLogin()
  } catch {
    warn(Error('Clear this site’s storage to forget this device.'))
  }
  await window.flushSSHView?.()
  window.lockVault()
  window.closeSSH()
  await window.clearDraft()
  await api('logout')
  location.reload()
})
let attachments = []
function thumbnails() {
  window.saveDraft()
  $('attachments').replaceChildren()
  attachments.forEach((url, i) => {
    const button = document.createElement('button'),
      image = new Image()
    button.setAttribute('aria-label', 'Remove image ' + (i + 1))
    image.src = url
    image.alt = ''
    button.append(image, ' ×')
    button.onclick = () => {
      attachments.splice(i, 1)
      thumbnails()
    }
    $('attachments').append(button)
  })
}
async function attach(files) {
  for (const file of files) {
    if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type))
      throw Error('Choose PNG, JPEG or WebP.')
    const url = await new Promise((resolve, reject) => {
      const r = new FileReader()
      r.onload = () => resolve(r.result)
      r.onerror = () => reject(r.error)
      r.readAsDataURL(file)
    })
    if (
      attachments.length >= 4 ||
      attachments.reduce((n, s) => n + s.split(',')[1].length * 0.75, file.size) > 8388608
    )
      throw Error('Limit of 4 images and 8 MiB per message.')
    attachments.push(url)
    thumbnails()
  }
}
$('attach').onclick = () => $('files').click()
$('files').onchange = (e) => {
  attach([...e.target.files]).catch(warn)
  e.target.value = ''
}
$('input').onpaste = (e) => {
  const images = [...e.clipboardData.files].filter((f) => f.type.startsWith('image/'))
  if (images.length) {
    e.preventDefault()
    attach(images).catch(warn)
  }
}
$('clearPrompt').onclick = () => {
  const input = $('input')
  input.value = ''
  window.saveDraft()
  input.focus()
}
$('send').onclick = async () => {
  const session = activeSession
  if (!session || pendingRuns.has(session)) return
  const input =
    $('input').value.trim() || (attachments.length ? 'Describe the attached image(s).' : '')
  if (!input) return
  $('input').value = ''
  window.saveDraft()
  if (!attachments.length && /^\/(?:search|library)(?: |$)/.test(input)) {
    tab('records')
    scope(input.startsWith('/library'))
    $('query').value = input.replace(/^\/\w+/, '').trim()
    $('kind').value = $('sessionId').value = ''
    await search().catch(warn)
    return
  }
  if (!attachments.length && input === '/memory') {
    tab('notes')
    await refresh().catch(warn)
    return
  }
  const requestId = Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, '0'),
  ).join('')
  const provider = activeProvider
  const sent = attachments
  attachments = []
  thumbnails()
  row('user', input, sent)
  window.prepareDust?.()
  pendingRuns.add(session)
  $('clearSession').disabled = true
  $('send').disabled = true
  $('send').textContent = 'Working…'
  $('taskStatus').textContent = 'Starting…'
  const background = !/^\s*[!/]/.test(input) || /^\s*\/parallel(?:\s|$)/.test(input)
  const subscribe = showProgress(session, background)
  let result, restored
  try {
    result = await api('run', {
      requestId,
      background: true,
      session,
      provider,
      input,
      images: sent.map((s) => s.split(',')[1]),
    })
    // The run receipt guarantees the backend has registered the feed.
    let wake
    if (result.pending && background) subscribe?.(() => wake?.())
    while (result.pending) {
      // Read the final result on stream close. Poll only as a fallback.
      await new Promise((resolve) => {
        const timer = setTimeout(resolve, 900)
        wake = () => {
          clearTimeout(timer)
          resolve()
        }
      })
      wake = null
      if (session !== activeSession || provider !== activeProvider) return
      result = await api('run-result', { session, provider, requestId })
    }
    if (session !== activeSession) return
    if (result.ok && !result.local && !result.switched && result.output)
      window.typingBurst(document.documentElement.lang === 'ko' ? '응답 수신' : 'Reply received')
    const edits=$('log').querySelector('.workFeed.live .edits')
    await refresh(result.switched ? null : session)
    if (session === activeSession && !result.switched)
      window.showSteps($('log'), result.timeline, true, edits)
    if (result.switched || result.local) row('agent', result.output)
    if (session === activeSession && !result.switched) {
      for (const video of result.recordings || []) {
        const controls = document.createElement('div')
        controls.className = 'row'
        recordingLink(controls, 'album/' + video.id)
        $('log').append(controls)
        $('log').scrollTop = $('log').scrollHeight
      }
    }
    if (!result.ok) {
      if (result.output === 'Cancelled') row('agent', 'Cancelled')
      else { window.coffeeResult(); warn(Error('Command failed. See Bash output.')) }
    }
  } catch (e) {
    if (session !== activeSession) return
    if (provider !== activeProvider) return
    if (e instanceof TypeError) {
      // Safari may lose the long POST while the agent continues. Retry only reads.
      const ko = document.documentElement.lang === 'ko'
      for (const delay of [300, 700, 1500, 3000, 5000]) {
        $('taskStatus').textContent = ko ? '다시 연결 중…' : 'Reconnecting…'
        await new Promise((resolve) => setTimeout(resolve, delay))
        if (session !== activeSession || provider !== activeProvider) return
        try {
          restored = await refresh(session)
          if (!restored) continue
          if (result || restored.lastRequest === requestId) {
            warn(Error(ko ? '연결이 복구되었습니다.' : 'Reconnected to your session.'))
            return
          }
          break
        } catch (error) {
          if (!(error instanceof TypeError)) break
        }
      }
      if (session !== activeSession || provider !== activeProvider) return
      e = Error(
        ko
          ? '작업 상태를 확인할 수 없습니다. 다시 보내기 전에 세션을 새로고침하세요.'
          : 'Could not confirm task status. Refresh this session before resending.',
      )
    }
    if (!result && !$('input').value && !attachments.length) {
      $('input').value = input
      attachments = sent
      thumbnails()
    }
    window.coffeeResult()
    row('agent', e.message)
    warn(e)
  } finally {
    pendingRuns.delete(session)
    if (activeSession === session && activeProvider === provider && !restored?.busy) {
      clearCodingFeed()
      updateMeter()
      window.stopCode()
      $('bashApproval').hidden = true
      $('workerControls').replaceChildren()
      $('clearSession').disabled = false
      window.taskKeys($('log'), false, null, false, true)
      $('send').disabled = false
      $('send').textContent = 'Send ↑'
    }
  }
}
$('input').onkeydown = (e) => {
  if (
    e.key === 'Enter' &&
    !e.isComposing &&
    e.keyCode !== 229 &&
    !e.shiftKey &&
    !matchMedia('(pointer:coarse)').matches
  ) {
    e.preventDefault()
    $('send').click()
  }
}
function tab(active, save = true) {
  window.stopDust?.()
  if (meterShell !== (active === 'vibeShell')) {
    meterShell = active === 'vibeShell'
    clearMeter()
    if (!meterShell) updateMeter()
  }
  const ssh = active === 'shell' || active === 'vibeShell'
  if (save && (ssh || !$('ssh').hidden)) window.saveSSHView(ssh, active === 'vibeShell')
  if (active !== 'vibeShell') window.hideVibe?.()
  $('secret').value = ''
  window.consoleApi.navigate(active)
  if (active === 'vibeShell') window.showVibe()
  requestAnimationFrame(() => {
    const page = document.querySelector('#desk > section:not([hidden])')
    if (page) window.transitionPage(page, $(active))
    if (active === 'shell') window.showSSH()
  })
}
bind('chat', async () => {
  tab('chat')
  await refresh()
})
bind('notes', async () => {
  tab('notes')
  await refresh()
})
bind('save', async () => {
  const name = $('name').value.trim()
  if (!name) throw Error('Give this note a title.')
  const tags = $('noteTags')
    .value.split(/[\s,]+/)
    .filter(Boolean)
    .map((t) => (t.startsWith('#') ? t : '#' + t))
    .join(' ')
  await api('save', { name, body: $('body').value, tags })
  await refresh()
  edit(name)
})
bind('remove', async () => {
  const name = $('name').value
  if (Object.hasOwn(notes, name) && confirm('Delete ' + name + '?')) {
    await api('delete', { name })
    await refresh()
    edit()
  }
})
refresh()
  .then(() => edit())
  .catch(async (e) => {
    if (!e.message.startsWith('Sign-in')) return warn(e)
    if (!$('pair').hidden || $('unlock').disabled) return
    $('unlock').disabled = true
    try {
      if (localStorage.getItem('supercode.login.v1') && !$('words').value) await signIn(null, true)
    } catch {
      warn(Error('Automatic sign-in unavailable. Please sign in again.'))
    } finally {
      $('unlock').disabled = false
    }
  })

let selected
let modelRequest = 0
let advisorRequest = 0
const hasCliCatalog = provider => provider === 'codex-cli' || provider === 'grok-cli'
async function loadAdvisorModels() {
  const request = ++advisorRequest
  const list = $('advisorModels')
  const provider = $('advisorProvider').value
  list.hidden = true
  list.replaceChildren()
  if (selected !== 'ollama' || !$('advisorEnabled').checked || !hasCliCatalog(provider)) return
  try {
    const { models } = await api('models', { provider })
    if (request !== advisorRequest) return
    for (const name of models) list.add(new Option(name, name))
    list.value = $('advisorModel').value
    list.hidden = !models.length
  } catch (e) {
    if (request === advisorRequest) warn(e)
  }
}
$('advisorModels').onchange = () => {
  $('advisorModel').value = $('advisorModels').value
}
$('advisorModel').oninput = () => {
  $('advisorModels').value = $('advisorModel').value
}
$('model').oninput = () => {
  $('models').value = $('model').value
}
function showSettings(settings, { chosen = settings.active, autoLoadModels = true } = {}) {
  $('providers').replaceChildren()
  $('askExternal').checked = settings.askExternal !== false
  $('askBash').checked = settings.askBash === true
  const advisor = $('advisorProvider')
  const updateAdvisor = () => {
    const item = settings.providers.find((p) => p.name === advisor.value)
    $('advisorModelField').hidden = !item
    $('advisorModel').value = item?.model || ''
    $('advisorHint').textContent = !item
      ? ''
      : item.cli
        ? 'Uses the signed-in ' + names[item.name] + ' account on this host. Plan limits apply.'
      : item.saved
        ? 'Uses the saved ' + names[item.name] + ' key.'
        : 'Choose ' + names[item.name] + ' above and save its key first.'
  }
  const enabled = $('advisorEnabled')
  enabled.checked = settings.advisor?.enabled === true
  const updateEnabled = () => {
    advisor.disabled = !enabled.checked
    $('advisorModel').disabled = !enabled.checked
    $('advisorHint').hidden = !enabled.checked
  }
  enabled.onchange = () => { updateEnabled(); loadAdvisorModels() }
  advisor.onchange = () => { updateAdvisor(); loadAdvisorModels() }
  updateEnabled()
  advisor.value = settings.advisor?.provider || 'openai'
  updateAdvisor()
  if (advisor.value) $('advisorModel').value = settings.advisor.model
  for (const item of settings.providers) {
    const button = document.createElement('button')
    const label = document.createElement('strong'),
      state = document.createElement('small')
    label.textContent = names[item.name]
    state.textContent =
      item.name === settings.active
        ? 'Active'
        : item.cli
          ? item.installed ? 'Installed' : 'Not found'
        : item.name === 'ollama'
          ? 'Local'
          : item.configured
            ? 'Key set'
            : 'No key'
    button.append(label, state)
    const selectProvider = (loadCatalog) => {
      selected = item.name
      loadAdvisorModels()
      resetModels()
      $('replaceKey').disabled = true
      $('keySaved').hidden = true
      for (const other of $('providers').children)
        other.setAttribute('aria-pressed', String(button === other))
      $('localPresets').hidden = selected !== 'ollama'
      $('localPreset').value = ''
      $('model').value = item.model
      $('secret').value = ''
      $('saved').textContent = ''
      $('keyField').hidden = !item.keyName
      $('keyName').textContent = item.keyName
      $('secret').placeholder = item.configured ? 'Leave blank to keep saved key' : 'Paste API key'
      $('providerTitle').textContent = names[selected]
      $('cliSetup').hidden = !item.cli
      $('loadModels').hidden = !!item.cli && !hasCliCatalog(selected)
      $('cliResult').textContent = ''
      if (item.cli) {
        const ko = document.documentElement.lang === 'ko'
        $('cliLogin').textContent = item.cli === 'claude' ? 'claude auth login' : item.cli + ' login'
        $('keyStatus').textContent = item.installed ? 'CLI · Installed' : 'CLI · Not found'
        $('keyHelp').textContent = ko
          ? 'Supercode 서버에서 아래 명령으로 로그인 후 확인하세요. 모델 ID를 default로 두면 CLI 기본 모델을 사용합니다. 텍스트가 클라우드로 전송되며 구독 한도 또는 추가 요금이 적용될 수 있습니다. API 키로 자동 전환하지 않습니다.'
          : 'Sign in on the Supercode host with the command below. Keep default for the CLI’s model. Text goes to the cloud and plan limits or extra charges may apply. No API key fallback.'
        $('checkCli').textContent = ko ? '로그인 확인' : 'Check login'
        if (loadCatalog && item.installed && hasCliCatalog(selected)) loadModels(false)
        return
      }
      $('keyStatus').textContent = !item.keyName
        ? 'Local'
        : item.configured
          ? 'Key configured'
          : 'Key needed'
      $('keyHelp').textContent = !item.keyName
        ? 'Start Ollama on the server and install this model first.'
        : 'Saved keys are never displayed. The next request will use this configuration.'
    }
    button.onclick = () => selectProvider(true)
    $('providers').append(button)
    if (item.name === chosen) selectProvider(autoLoadModels)
  }
  for (const b of $('providers').children)
    if (!b.hasAttribute('aria-pressed')) b.setAttribute('aria-pressed', 'false')
}
bind('checkCli', async () => {
  const provider = selected
  const ko = document.documentElement.lang === 'ko'
  $('cliResult').textContent = ko ? '로그인 확인 중…' : 'Checking login…'
  try {
    await api('cli-status', { provider })
    if (provider === selected) {
      $('keyStatus').textContent = ko ? '로그인됨' : 'Signed in'
      $('cliResult').textContent = ko ? '연결 확인 완료' : 'CLI account connected'
      if (hasCliCatalog(provider) && $('models').hidden) loadModels(false)
    }
  } catch (e) {
    if (provider === selected) $('cliResult').textContent = e.message
  }
})
bind('setup', async () => {
  const settings = await api('settings')
  tab('setup')
  showSettings(settings)
})
$('replaceKey').onclick = async () => {
  const provider = selected,
    key = $('secret').value.trim()
  if (!key) return
  $('replaceKey').disabled = $('apply').disabled = $('secret').disabled = true
  try {
    const settings = await api('replace-key', { provider, key })
    if (selected !== provider) return
    const draft = $('model').value
    showSettings(settings, { chosen: provider })
    $('model').value = draft
    $('keySaved').hidden = false
  } catch (e) {
    warn(e)
  } finally {
    $('apply').disabled = $('secret').disabled = false
    $('replaceKey').disabled = !$('secret').value.trim()
  }
}
bind('apply', async () => {
  const fields = {
    askExternal: $('askExternal').checked,
    askBash: $('askBash').checked,
    provider: selected,
    key: $('secret').value.trim(),
    model: $('model').value.trim(),
  }
  $('secret').value = ''
  $('replaceKey').disabled = true
  resetModels()
  if (selected === 'ollama') {
    fields.advisor = {
      enabled: $('advisorEnabled').checked,
      provider: $('advisorProvider').value,
      model: $('advisorModel').value.trim(),
    }
  }
  const settings = await api('configure', fields)
  showSettings(settings, { autoLoadModels: false })
  $('saved').textContent = names[settings.active] + ' saved'
  await refresh(settings.active === activeProvider ? activeSession : null)
  edit()
})
for (const page of ['shell', 'vibeShell']) {
  bind(page, async () => {
    tab(page)
    await window.openSSH(currentWallet)
  })
}

window.switchSession = async (id) => {
  try {
    await api('switch-session', { provider: activeProvider, id })
    await refresh(id)
    window.slideIn($('log'))
  } catch (e) {
    warn(e)
  }
}
function renderSessions(data) {
  window.consoleApi.sessions(data.active, data.sessions)
  requestAnimationFrame(() =>
    $('sessions').querySelector('.chosen')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }),
  )
  $('send').disabled = !!data.busy || pendingRuns.has(data.active)
  $('clearSession').disabled = $('send').disabled
  $('send').textContent = $('send').disabled ? 'Working…' : 'Send ↑'
  if ($('send').disabled && !pendingRuns.has(data.active)) $('taskStatus').textContent = 'Working…'
  showProgress(data.active)
}
bind('manageSessions', async () => {
  const provider = activeProvider
  const state = await api('session-manager', { provider })
  const dialog = $('sessionManager')
  const list = $('sessionList')
  const error = $('managerError')
  error.textContent = ''
  const open = $('openSessions')
  const archived = $('archivedSessions')
  open.dataset.count = state.sessions.length
  archived.dataset.count = state.archives.length
  async function change(action, id) {
    error.textContent = ''
    list.inert = true
    try {
      const result = await api(action, { provider, id })
      dialog.close()
      await refresh(result.active)
    } catch (e) {
      if (dialog.open) error.textContent = e.message
      else warn(e)
    } finally {
      list.inert = false
    }
  }
  function render(history) {
    open.setAttribute('aria-pressed', String(!history))
    archived.setAttribute('aria-pressed', String(history))
    error.textContent = ''
    list.replaceChildren()
    for (const item of history ? state.archives : state.sessions) {
      const row = document.createElement('div')
      const details = document.createElement('button')
      details.className = 'sessionDetails'
      const name = document.createElement('strong')
      name.textContent = item.title
      const path = document.createElement('small')
      path.textContent = '#' + item.id + ' · ' + item.base
      details.title = item.base
      details.append(name, path)
      details.setAttribute('aria-current', String(item.id === activeSession))
      details.onclick = () => change(history ? 'restore-session' : 'switch-session', item.id)
      row.append(details)
      if (history || !item.master) {
        const button = document.createElement('button')
        button.textContent = history ? 'Restore' : item.busy ? 'Running' : 'Archive'
        button.dataset.action = history ? 'restore' : 'archive'
        button.disabled = !!item.busy
        button.onclick = () => change(history ? 'restore-session' : 'archive-session', item.id)
        row.append(button)
      }
      list.append(row)
    }
    if (!list.childElementCount) list.textContent = 'No archived sessions'
    list.scrollTop = 0
  }
  open.onclick = () => render(false)
  archived.onclick = () => render(true)
  $('closeManager').onclick = () => dialog.close()
  render(false)
  dialog.showModal()
  window.slideIn(dialog)
})
let renaming, editingSession
// Export the current visible transcript only. Never serialize session state or credentials.
function transcript() {
  const master = !$('vibe').hidden && !$('ssh').hidden
  const history = master ? $('vibeHistory') : $('log')
  if (master && history.dataset.loading === 'true') throw Error('History is still loading')
  const rows = Array.from(history.children, (el) => {
    if (!master) return el.historyItem
    const text = el.dataset.text
    if (!text) return
    return text.startsWith('❯ ')
      ? { role: 'user', content: text.slice(2) }
      : { role: 'status', content: text }
  }).filter(Boolean)
  if (!rows.length) throw Error(document.documentElement.lang === 'ko' ? '기록이 없습니다' : 'No history yet')
  return { rows, name: master ? 'master' : 'session-' + activeSession }
}
bind('copySession', () => {
  const { rows } = transcript()
  const labels = { user: 'YOU', command: 'BASH', shell: 'OUTPUT', agent: 'SUPERCODE', status: 'MASTER' }
  const text = rows.map(({ role, content }) => labels[role] + '\n' + content).join('\n\n')
  return window.copyContext($('copySession'), text)
})
bind('saveSession', () => {
  const { rows, name } = transcript()
  const file = new Blob(rows.map((row) => JSON.stringify(row) + '\n'), {
    type: 'application/x-ndjson;charset=utf-8',
  })
  const link = document.createElement('a')
  link.href = URL.createObjectURL(file)
  link.download = 'supercode-' + name + '.jsonl'
  document.body.append(link)
  link.click()
  link.remove()
  setTimeout(() => URL.revokeObjectURL(link.href), 60000)
})
bind('clearSession', async () => {
  const session = activeSession
  const provider = activeProvider
  const label = $('sessions').querySelector('.chosen')?.textContent || '#' + session
  if (!session) return
  if ($('log').querySelector('article')) window.prepareDust?.()
  if (!(await window.confirmSessionClear(label))) return
  if (session !== activeSession || provider !== activeProvider || pendingRuns.has(session)) return
  await api('clear-session', { session, provider })
  if (session !== activeSession || provider !== activeProvider) return
  const log = $('log')
  try {
    window.dissolveHistory?.(log)
  } finally {
    log.replaceChildren()
    await refresh(session)
  }
})
bind('master', async () => {
  const result = await api('master', { provider: activeProvider })
  await refresh(result.active)
})
function renderTeam(data) {
  const team = $('team')
  team.replaceChildren()
  team.hidden = !data.sessions.find((s) => s.id === data.active)?.master
  if (team.hidden) return
  for (const s of data.sessions.filter((s) => !s.master)) {
    const line = document.createElement('div'),
      open = document.createElement('button'),
      edit = document.createElement('button'),
      send = document.createElement('button')
    const title = document.createElement('strong'),
      path = document.createElement('small')
    open.append(title, path)
    title.textContent = (s.busy ? '● ' : '○ ') + s.title
    path.textContent = s.base || s.cwd
    open.onclick = () => [...$('sessions').children][data.sessions.indexOf(s)].click()
    edit.textContent = '•••'
    edit.onclick = () => sessionDialog(true, s)
    send.textContent = s.busy ? 'Running' : 'Send ↑'
    send.disabled = s.busy
    send.onclick = async () => {
      const input = $('input').value.trim()
      if (!input || attachments.length) {
        $('input').focus()
        return
      }
      const source = activeSession
      $('input').value = ''
      window.saveDraft()
      send.disabled = true
      send.textContent = 'Running'
      try {
        const result = await api('run', { provider: activeProvider, session: s.id, input })
        if (activeSession === source) {
          await refresh(source)
          row('agent', s.title + ' · ' + result.output)
        }
      } catch (e) {
        warn(e)
        send.disabled = false
        send.textContent = 'Send ↑'
      }
    }
    line.append(open, edit, send)
    team.append(line)
  }
}
function sessionDialog(rename, item) {
  folderRequest++
  $('confirmSession').disabled = false
  editingSession = item?.id || activeSession
  renaming = rename
  $('sessionHeading').textContent = rename ? 'Edit session' : 'New session'
  $('folderError').textContent = ''
  $('baseFolder').value = item?.base || item?.cwd || $('cwdButton').title
  $('folders').replaceChildren()
  $('sessionName').value = rename
    ? item?.title || $('sessions').querySelector('.chosen').textContent
    : ''
  $('sessionSheet').showModal()
  window.slideIn($('sessionSheet'))
  $('sessionName').focus()
}
$('newSession').onclick = () => sessionDialog(false)
$('renameSession').onclick = () => sessionDialog(true)
$('cancelSession').onclick = () => $('sessionSheet').close()
$('sessionName').onkeydown = (e) => {
  if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) $('confirmSession').click()
}
bind('confirmSession', async () => {
  const title = $('sessionName').value.trim()
  const base = $('baseFolder').value.trim()
  if (!base) {
    $('baseFolder').reportValidity()
    return
  }
  let result
  try {
    result = await api(renaming ? 'rename-session' : 'new-session', {
      provider: activeProvider,
      id: editingSession,
      title: title || undefined,
      base,
    })
  } catch (e) {
    $('folderError').textContent = e.message
    return
  }
  $('sessionSheet').close()
  if (renaming && editingSession !== activeSession)
    result = await api('switch-session', { id: activeSession, provider: activeProvider })
  await refresh(result.active)
  window.celebrate($('newSession'))
})
$('changeFolder').onclick = $('cwdButton').onclick = () => {
  sessionDialog(true)
  $('baseFolder').focus()
  folders($('baseFolder').value)
}
let folderRequest = 0
$('baseFolder').oninput = () => {
  folderRequest++
  $('confirmSession').disabled = false
  $('folderError').textContent = ''
  $('folders').replaceChildren()
}
async function folders(path) {
  const request = ++folderRequest
  $('confirmSession').disabled = true
  const list = $('folders')
  $('folderError').textContent = ''
  try {
    const result = await api('folders', { path, session: editingSession, provider: activeProvider })
    if (request !== folderRequest) return
    $('baseFolder').value = result.cwd
    list.replaceChildren()
    for (const name of result.dirs) {
      const b = document.createElement('button')
      b.textContent = '▱  ' + name
      b.onclick = () => folders(result.cwd + '/' + name)
      list.append(b)
    }
    list.scrollTop = 0
  } catch (e) {
    if (request === folderRequest) $('folderError').textContent = e.message
  } finally {
    if (request === folderRequest) $('confirmSession').disabled = false
  }
}
$('folderParent').onclick = () => folders($('baseFolder').value + '/..')
$('folderHome').onclick = () => folders('~')
$('browseBase').onclick = () => folders($('baseFolder').value)
$('baseFolder').onkeydown = (e) => {
  if (e.key === 'Enter' && !e.isComposing && e.keyCode !== 229) {
    e.preventDefault()
    $('confirmSession').click()
  }
}
$('modelQuick').onclick = () => $('setup').click()
function resetModels() {
  modelRequest++
  $('models').hidden = true
  $('models').replaceChildren()
  $('loadModels').setAttribute('aria-expanded', 'false')
  $('modelResult').textContent = ''
}
$('localPreset').onchange = () => {
  if (selected !== 'ollama' || !$('localPreset').value) return
  $('model').value = $('localPreset').value
  resetModels()
  $('localPreset').value = ''
}
$('models').onchange = () => {
  $('model').value = $('models').value
}
$('secret').oninput = () => {
  resetModels()
  $('keySaved').hidden = true
  $('replaceKey').disabled = !$('secret').value.trim()
}
bind('loadModels', () => loadModels(true))
async function loadModels(focus) {
  const provider = selected,
    key = $('secret').value.trim()
  resetModels()
  const request = modelRequest
  $('modelResult').textContent = 'Working…'
  try {
    const { models } = await api('models', { provider, key })
    if (request !== modelRequest || provider !== selected || key !== $('secret').value.trim()) return
    $('models').replaceChildren()
    for (const name of models) $('models').add(new Option(name, name))
    $('models').value = $('model').value
    $('models').hidden = !models.length
    $('loadModels').setAttribute('aria-expanded', String(!!models.length))
    $('modelResult').textContent = models.length ? 'Select model' : 'No models available'
    if (focus && models.length) $('models').focus()
  } catch (e) {
    if (request === modelRequest && provider === selected && key === $('secret').value.trim())
      $('modelResult').textContent = e.message
  }
}

const protocol = performance.getEntriesByType('navigation')[0]?.nextHopProtocol || ''
$('protocol').textContent = protocol.startsWith('h3')
  ? 'HTTP/3'
  : protocol === 'h2'
    ? 'HTTP/2'
    : protocol.toUpperCase()
if (location.protocol === 'https:' && 'serviceWorker' in navigator)
  navigator.serviceWorker.register('/sw.js').catch(() => {})
let captureTarget
bind('capture', async () => {
  const target = JSON.stringify([currentWallet, activeProvider, activeSession])
  const { image } = await api('capture')
  if (target !== JSON.stringify([currentWallet, activeProvider, activeSession])) return
  captureTarget = target
  $('screenPreview').src = 'data:image/png;base64,' + image
  $('screenQuestion').value = $('input').value
  $('screenSheet').showModal()
  $('screenQuestion').focus()
})
$('dropScreen').onclick = () => $('screenSheet').close()
$('screenSheet').onclose = () => {
  $('screenPreview').removeAttribute('src')
  $('screenQuestion').value = ''
}
bind('askScreen', async () => {
  if (
    captureTarget !== JSON.stringify([currentWallet, activeProvider, activeSession]) ||
    pendingRuns.has(activeSession)
  )
    throw Error('Session busy or changed')
  const url = $('screenPreview').src
  if (
    attachments.length >= 4 ||
    [...attachments, url].reduce((n, s) => n + s.split(',')[1].length * 0.75, 0) > 8388608
  )
    throw Error('Limit of 4 images and 8 MiB per message.')
  attachments.push(url)
  $('input').value =
    $('screenQuestion').value.trim() || 'Describe this screen and help diagnose visible problems.'
  $('screenSheet').close()
  $('send').click()
})
async function loadLogs() {
  window.consoleApi.events((await api('logs')).rows)
}
bind('logs', async () => {
  tab('logs')
  await loadLogs()
})
bind('reloadLogs', loadLogs)

let asset,
  albumTicket = 0,
  albumDebounce
async function gallery(more = false) {
  const ticket = ++albumTicket
  const grid = $('tiles')
  const page = await api('album', {
    q: $('albumSearch').value,
    offset: more ? grid.childElementCount : 0,
  })
  if (ticket !== albumTicket) return
  if (!more) grid.replaceChildren()
  for (const item of page.rows) {
    const b = document.createElement('button'),
      name = document.createElement('strong'),
      meta = document.createElement('small')
    const url = 'album/' + item.id
    name.textContent = item.name
    meta.textContent = [sizeLabel(item.bytes), item.tags].join('  ')
    if (item.mime.startsWith('image/')) {
      const img = new Image()
      img.loading = 'lazy'
      img.alt = ''
      img.src = url
      b.append(img)
    } else {
      const cover = document.createElement('span')
      cover.textContent = item.mime.startsWith('video/')
        ? '▶  VIDEO'
        : item.name.split('.').pop().toUpperCase().slice(0, 8)
      b.append(cover)
    }
    b.append(name, meta)
    b.onclick = async () => {
      asset = item
      $('assetTitle').textContent = item.name
      $('editTags').value = item.tags
      $('assetDownload').href = url
      $('assetDownload').download = item.name
      const view = $('assetView')
      view.replaceChildren()
      $('assetSheet').showModal()
      if (item.mime.startsWith('video/') || item.mime.startsWith('image/')) {
        const media = document.createElement(item.mime.startsWith('video/') ? 'video' : 'img')
        media.controls = true
        media.playsInline = true
        media.src = url
        view.append(media)
        if (item.mime === 'video/mp4') {
          const controls = document.createElement('div')
          controls.className = 'row'
          recordingLink(controls, url)
          view.append(controls)
        }
      } else if (item.mime === 'text/plain') {
        const preview = document.createElement('pre')
        view.append(preview)
        try {
          preview.textContent = await (
            await fetch(url, { headers: { Range: 'bytes=0-65535' } })
          ).text()
        } catch (e) {
          warn(e)
        }
      } else {
        const open = document.createElement('a')
        open.href = url
        open.target = '_blank'
        open.rel = 'noopener'
        open.textContent = 'Open'
        view.append(open)
      }
    }
    grid.append(b)
  }
  $('moreAssets').hidden = !page.more
  $('albumStatus').textContent = grid.childElementCount + (page.more ? ' +' : '')
}
function sizeLabel(n) {
  return n < 1024
    ? n + ' B'
    : n < 1048576
      ? (n / 1024).toFixed(1) + ' KiB'
      : (n / 1048576).toFixed(1) + ' MiB'
}
bind('album', async () => {
  tab('album')
  await gallery()
})
bind('moreAssets', () => gallery(true))
$('albumSearch').oninput = () => {
  clearTimeout(albumDebounce)
  albumDebounce = setTimeout(() => gallery().catch(warn), 200)
}
$('closeAsset').onclick = () => $('assetSheet').close()
$('assetSheet').onclose = () => {
  $('assetView').replaceChildren()
  asset = null
}
bind('saveTags', async () => {
  await api('album-tag', { id: asset.id, tags: $('editTags').value })
  $('assetSheet').close()
  await gallery()
})
$('addAsset').onclick = () => $('assetFiles').click()
$('assetFiles').onchange = async (e) => {
  const progress = $('mediaProgress')
  $('addAsset').disabled = true
  progress.hidden = false
  try {
    for (const file of e.target.files) {
      const params = new URLSearchParams({ name: file.name, tags: $('assetTags').value })
      progress.value = 0
      await new Promise((resolve, reject) => {
        const req = new XMLHttpRequest()
        req.open('POST', 'album?' + params)
        req.upload.onprogress = (e) => {
          if (e.lengthComputable) progress.value = e.loaded / e.total
        }
        req.onerror = req.onabort = () => reject(Error('Upload interrupted'))
        req.onload = () =>
          req.status === 200 ? resolve() : reject(Error(req.responseText || 'Upload failed'))
        req.send(file)
      })
    }
    $('albumSearch').value = ''
    await gallery()
  } catch (e) {
    warn(e)
  } finally {
    progress.hidden = true
    $('addAsset').disabled = false
    e.target.value = ''
  }
}
