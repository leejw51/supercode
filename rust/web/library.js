'use strict'
let all = false
function scope(global) {
  all = global
  $('here').classList.toggle('active', !all)
  $('everywhere').classList.toggle('active', all)
}
for (const name of ['here', 'everywhere'])
  bind(name, async () => {
    scope(name === 'everywhere')
    $('sessionId').value = ''
    await search()
  })
const kinds = {
  prompt: 'Prompts',
  answer: 'Answers',
  command: 'Commands',
  output: 'Output',
  note: 'Notes',
  text: 'Text files',
  image: 'Images',
  file: 'Other files',
}
for (const [code, title] of Object.entries(kinds)) $('kind').add(new Option(title, code))
const date = (t) =>
  new Date(t * 1000).toLocaleString(document.documentElement.lang, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
const size = (b) =>
  b < 1024
    ? b + ' B'
    : b < 1048576
      ? (b / 1024).toFixed(1) + ' KiB'
      : (b / 1048576).toFixed(1) + ' MiB'
const sum = (group) => Object.values(group).reduce((a, b) => a + b, 0)
function element(tag, text, cls) {
  const el = document.createElement(tag)
  el.textContent = text
  if (cls) el.className = cls
  return el
}
function actionButton(cls, fn) {
  const button = element('button', '', cls)
  button.onclick = () => fn().catch(warn)
  return button
}
function renderRows(target, rows) {
  const list = $(target)
  list.replaceChildren()
  if (!rows.length)
    list.append(
      element(
        'p',
        target === 'hits'
          ? 'No matches. Change the search or reset filters.'
          : 'Run a command, save a note or add a file to get started.',
        'empty',
      ),
    )
  for (const r of rows) {
    const button = actionButton('record', () => inspect(r.id, r.provider))
    const info = element('span', '', 'recordText')
    const primary = ['prompt', 'answer', 'command', 'output'].includes(r.kind) ? r.preview : r.title
    if (r.provider) info.append(element('small', names[r.provider] + ' · ' + r.project))
    info.append(
      element('strong', primary || r.title),
      element(
        'small',
        '#' +
          r.id +
          ' · ' +
          size(r.bytes) +
          (r.session ? ' · Session ' + r.session : '') +
          (r.title === primary && r.preview ? ' · ' + r.preview : ''),
      ),
    )
    if (r.tags || r.hashtags)
      info.append(element('small', [r.tags, r.hashtags].join(' '), 'tagLine'))
    button.append(
      element('span', kinds[r.kind] || r.kind, 'badge ' + r.kind),
      info,
      element('time', date(r.time)),
    )
    list.append(button)
  }
}
let usageVersion = 0
function watchUsage() {
  const version = ++usageVersion
  const performancePanel = element('section', '', 'panel engineTimes')
  performancePanel.id = 'engineTimes'
  $('engineTimes')?.remove()
  $('metrics').before(performancePanel)
  const ko = document.documentElement.lang === 'ko'
  const timing = { coding: [], shell: [] }
  const updateTiming = (mode, entries = []) => {
    timing[mode] = entries
    const rows = [...timing.coding, ...timing.shell]
    performancePanel.hidden = !rows.length
    if (!rows.length) return
    const table = document.createElement('table')
    const head = table.createTHead().insertRow()
    for (const title of ko
      ? ['실행 위치', 'AI 응답', '대기열', 'Bash', '호출', '토큰', '입력 캐시', '반복']
      : ['Worker', 'AI time', 'Queue', 'Bash', 'Calls', 'Tokens', 'Cached input', 'Repeats']) {
      head.append(element('th', title))
    }
    const seconds = (n) => (n / 1000).toFixed(2) + 's'
    const body = table.createTBody()
    for (const item of rows) {
      const row = body.insertRow()
      const label =
        item.slot == null ? 'Vibe Coding' : 'SSH · ' + String(item.slot).padStart(2, '0')
      row.append(element('th', label))
      for (const value of [
        seconds(item.ai),
        seconds(item.queue),
        seconds(item.bash),
        item.calls,
        count(item.tokens),
        item.cache == null ? '—' : item.cache.toFixed(1) + '%',
        item.repeats,
      ]) {
        row.insertCell().textContent = value
      }
    }
    const heading = element(
      'div',
      ko ? '최근 실행 · 완료된 단계 기준' : 'Latest run per worker · completed steps',
      'eyebrow',
    )
    performancePanel.replaceChildren(heading, table)
  }
  performancePanel.hidden = true
  const count = (n) => (n == null ? '—' : n.toLocaleString())
  const render = (id, u, fallback) => {
    if (document.documentElement.lang === 'ko') {
      $(id + 'Tokens').textContent = !u
        ? {
            'Loading token usage…': '사용량을 불러오는 중…',
            'No token usage reported': '기록된 사용량 없음',
            'Token usage unavailable': '사용량을 불러올 수 없습니다',
          }[fallback]
        : u.partial && !u.tokens
          ? '토큰 수 확인 불가'
          : count(u.tokens) + (u.partial ? ' 토큰 (일부 집계)' : ' 토큰')
      $(id + 'Breakdown').textContent = u
        ? '입력 ' +
          count(u.input) +
          ' · 출력 ' +
          count(u.output) +
          ' · API 호출 ' +
          count(u.calls) +
          '회'
        : ''
      $(id + 'Cost').textContent = !u
        ? ''
        : u.cost
          ? (u.partialCost ? '일부 추정 비용 · ' : '추정 비용 · ') + u.cost
          : '비용 확인 불가'
      return
    }
    $(id + 'Tokens').textContent = !u
      ? fallback
      : u.partial && !u.tokens
        ? 'Token count unavailable'
        : count(u.tokens) + (u.partial ? ' reported tokens' : ' tokens')
    $(id + 'Breakdown').textContent = !u
      ? ''
      : count(u.input) +
        ' input · ' +
        count(u.output) +
        ' output · ' +
        count(u.calls) +
        (u.calls === 1 ? ' API call' : ' API calls')
    $(id + 'Cost').textContent = !u
      ? ''
      : u.cost
        ? (u.partialCost ? 'Partial estimate · ' : 'Estimated · ') + u.cost
        : 'Cost unavailable'
  }
  const show = (data, fallback) => {
    const total = data?.local?.tokens + data?.cloud?.tokens
    for (const id of ['local', 'cloud']) {
      const ring = $(id + 'Share')
      ring.hidden = !total || !!data.local.partial || !!data.cloud.partial
      if (ring.hidden) continue
      const fraction = data[id].tokens / total
      ring.style.setProperty('--share', fraction * 360 + 'deg')
      const local = Math.round((data.local.tokens * 100) / total)
      ring.textContent = (id === 'local' ? local : 100 - local) + '%'
      ring.title =
        document.documentElement.lang === 'ko'
          ? '분류된 폴더 토큰 중 비율'
          : 'Share of classified tokens in this folder'
      ring.setAttribute('aria-label', ring.title + ' · ' + ring.textContent)
    }
    for (const id of ['local', 'cloud', 'task']) render(id, data?.[id], fallback)
    const old = data?.unknown
    $('usageUnknown').textContent = old?.calls
      ? document.documentElement.lang === 'ko'
        ? '미분류 기록 · ' + count(old.calls) + '회 · ' + count(old.tokens) + ' 토큰'
        : 'Unclassified history · ' +
          count(old.calls) +
          ' calls · ' +
          count(old.tokens) +
          ' reported tokens'
      : ''
  }
  show(null, 'Loading token usage…')
  const summary = $('batchSummary')
  summary.hidden = true
  let pending = false
  const update = async () => {
    if (version !== usageVersion || $('dashboard').hidden || $('desk').hidden) return
    const session = activeSession
    const provider = activeProvider
    const current = () =>
      version === usageVersion && session === activeSession && provider === activeProvider
    try {
      if (!pending && !document.hidden) {
        pending = true
        api('vibe-status', { summaryOnly: true })
          .then((batch) => {
            if (!current()) return
            updateTiming('shell', batch.performance)
            summary.hidden = !batch.hasBatch
            summary.textContent = batch.summary
            summary.dataset.running = String(batch.running)
          })
          .catch(() => {
            if (current()) {
              summary.hidden = true
              updateTiming('shell')
            }
          })
          .finally(() => {
            pending = false
          })
      }
      const u = await api('task-usage', { session, provider })
      if (!current()) return
      updateTiming('coding', u?.task?.performance)
      show(u, 'No token usage reported')
    } catch {
      if (current()) {
        updateTiming('coding')
        show(null, 'Token usage unavailable')
      }
    } finally {
      if (version === usageVersion) setTimeout(update, 2000)
    }
  }
  requestAnimationFrame(update)
}
async function dashboard() {
  tab('overview')
  watchUsage()
  const [stats, latest] = await Promise.all([api('dashboard'), api('search', { limit: 5 })])
  $('metrics').replaceChildren()
  for (const [label, value, kind] of [
    ['Sessions', stats.sessions],
    ['Records', sum(stats.counts), ''],
    ['Images', stats.counts.image || 0, 'image'],
    ['Content size', size(sum(stats.sizes))],
  ]) {
    const card =
      kind === undefined ? element('div', '', 'metric') : actionButton('metric', () => browse(kind))
    card.append(element('span', label), element('strong', value.toLocaleString()))
    $('metrics').append(card)
  }
  const dist = $('distribution')
  dist.replaceChildren()
  for (const [kind, count] of Object.entries(stats.counts).sort((a, b) => b[1] - a[1])) {
    const b = actionButton('bar', () => browse(kind))
    const meter = document.createElement('progress')
    meter.max = sum(stats.counts)
    meter.value = count
    b.append(element('span', kinds[kind]), meter, element('span', count))
    dist.append(b)
  }
  if (!dist.childElementCount) dist.append(element('p', 'No records yet.'))
  $('recent').replaceChildren()
  for (const r of stats.recent) {
    const b = actionButton('session', () => browse('', r.id))
    b.append(
      element('strong', r.title || 'Session ' + r.id),
      element('small', '#' + r.id + ' · ' + r.count + ' · ' + date(r.time)),
    )
    $('recent').append(b)
  }
  if (!stats.sessions) $('recent').append(element('p', 'Start a conversation to see it here.'))
  renderRows('latest', latest.rows)
  window.revealMetrics()
}
const pageSize = 15
let offset = 0,
  request = 0,
  debounce
async function search(start = 0) {
  const current = ++request
  const data = await api('search', {
    all,
    q: $('query').value.trim(),
    kind: $('kind').value,
    session: Number($('sessionId').value) || null,
    limit: pageSize,
    offset: start,
  })
  if (current !== request) return
  offset = start
  $('range').textContent = data.total
    ? start + 1 + '–' + (start + data.rows.length) + ' / ' + data.total
    : '0'
  $('prev').disabled = !start
  $('next').disabled = start + pageSize >= data.total
  renderRows('hits', data.rows)
  $('browser').scrollTop = 0
}
function browse(kind = '', session = '') {
  scope(false)
  tab('records')
  $('kind').value = kind
  $('sessionId').value = session
  $('query').value = ''
  return search()
}
async function inspect(id, provider) {
  const ref = { id, provider, all: !!provider }
  const r = await api('record', ref)
  $('tags').value = r.tags
  bind('tagRecord', async () => {
    await api('tag', { ...ref, tags: $('tags').value })
    $('inspect').close()
    if (!$('browser').hidden) await search(offset)
    else await dashboard()
  })
  $('detailTitle').textContent = r.title
  $('detailMeta').textContent =
    '#' +
    id +
    ' · ' +
    r.kind +
    ' · ' +
    new Date(r.time * 1000).toLocaleString() +
    (r.session ? ' · Session ' + r.session : '')
  const box = $('detailBody')
  box.replaceChildren()
  if (r.kind === 'image') {
    const img = new Image()
    img.src = 'data:' + r.mime + ';base64,' + r.data
    img.alt = r.title
    box.append(img)
  }
  if (r.body) box.append(element('pre', r.body))
  $('sessionLink').hidden = !r.session || !!provider
  $('sessionLink').onclick = () => {
    $('inspect').close()
    browse('', r.session).catch(warn)
  }
  $('download').onclick = () => {
    const bytes = r.data === null ? r.body : Uint8Array.from(atob(r.data), (x) => x.charCodeAt(0))
    const url = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }))
    const a = document.createElement('a')
    a.href = url
    a.download =
      r.data === null
        ? 'record-' + id + '.txt'
        : r.session
          ? 'image-' + id + '.' + r.mime.split('/')[1]
          : r.title
    a.click()
    setTimeout(() => URL.revokeObjectURL(url), 10000)
  }
  $('inspect').showModal()
}
bind('dashboardShell', () => $('vibeShell').click())
bind('overview', dashboard)
bind('reloadStats', dashboard)
bind('records', () => browse())
bind('allRecords', () => browse())
bind('resetQuery', () => browse())
$('prev').onclick = () => search(Math.max(0, offset - pageSize)).catch(warn)
$('next').onclick = () => search(offset + pageSize).catch(warn)
for (const id of ['query', 'kind', 'sessionId'])
  $(id).oninput = () => {
    clearTimeout(debounce)
    debounce = setTimeout(() => search().catch(warn), 180)
  }
$('closeDetail').onclick = () => $('inspect').close()
$('addFile').onclick = () => {
  $('uploadError').textContent = ''
  $('upload').showModal()
}
$('cancelUpload').onclick = () => $('upload').close()
bind('saveFile', async () => {
  const file = $('asset').files[0]
  if (!file || file.size > 8388608) throw Error('Select a file up to 8 MiB.')
  const data = await new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result.split(',')[1])
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })
  await api('upload', { name: file.name, caption: $('caption').value, data })
  $('asset').value = ''
  $('caption').value = ''
  $('upload').close()
  await browse()
})
