const $ = (id) => document.getElementById(id)
const ko = () => document.documentElement.lang === 'ko'
const put = (el, text) => {
  if (el.textContent !== text) el.textContent = text
}
export function showMode(mode, active, advising) {
  const badge = $('vibeMode')
  const info = $('vibeModeInfo')
  const labels = ko()
    ? {
        local: [
          '완전 로컬',
          '개인정보 보호 우선',
          'Ollama에서 처리하며 클라우드 AI로 작업 내용을 보내지 않습니다.',
        ],
        hybrid: [
          '하이브리드',
          '비용 절약',
          'Ollama가 먼저 작업합니다. 막힐 때만 설정된 클라우드 Advisor에 조언을 요청합니다. 유료 요청에는 API 키가 필요합니다.',
        ],
        cloud: [
          '완전 클라우드',
          '속도 우선',
          '작업 내용과 명령 출력이 클라우드 AI 서버로 전송됩니다. 노드별 API 비용이 발생할 수 있으며 속도는 모델과 네트워크에 따라 달라집니다.',
        ],
      }
    : {
        local: [
          'Local only',
          'Privacy first',
          'Ollama processes tasks locally. No task data goes to cloud AI.',
        ],
        hybrid: [
          'Hybrid',
          'Lower cloud costs',
          'Ollama works first. Only when stuck can it consult the configured cloud Advisor. Paid requests require an API key.',
        ],
        cloud: [
          'Cloud only',
          'Speed first',
          'Task content and command output go to the cloud AI provider. Each node may incur API charges. Speed depends on the model and network.',
        ],
      }
  badge.hidden = !labels[mode]
  if (badge.hidden) return
  const [title, benefit, detail] = labels[mode]
  put($('vibeModeLabel'), advising ? (ko() ? '클라우드 자문 중' : 'Cloud Advisor') : title)
  badge.dataset.mode = mode
  badge.dataset.signal = advising || mode === 'cloud' ? 'cloud' : 'local'
  badge.classList.toggle('vsProcessing', active || advising)
  const key = mode + ko()
  if (info.dataset.key === key) return
  info.dataset.key = key
  info.replaceChildren()
  for (const [id, [name, hint, copy]] of Object.entries(labels)) {
    const row = document.createElement('section')
    row.dataset.mode = id
    const heading = document.createElement('strong')
    heading.textContent = (id === mode ? '✓ ' : '') + name + ' · ' + hint
    row.append(heading, copy)
    info.append(row)
  }
  info.append(
    ko()
      ? 'AI 처리 기준입니다. SSH 및 Bash의 네트워크 연결은 별도입니다.'
      : 'AI processing only. SSH and Bash can still use the network.',
  )
  badge.title = title + ' · ' + benefit + ' — ' + detail
}

export function eraseButton(button, label) {
  button.title = label
  button.setAttribute('aria-label', label)
  button.innerHTML =
    '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7"/></svg>'
}

export function confirmClear(scope, number) {
  const modal = $('vibeConfirm')
  const cancel = $('vibeCancelClear')
  const apply = $('vibeConfirmClear')
  const [title, detail, action] = (
    ko()
      ? {
          session: [
            '이 세션의 기록을 지울까요?',
            '대화, 명령어와 출력, AI 작업 기록 및 세션 사용량을 삭제합니다. 되돌릴 수 없습니다.',
            '기록 지우기',
          ],
          delete: [
            number + '번 노드를 삭제할까요?',
            '이 노드의 SSH 세션을 닫고 목록에서 제거합니다. 실행 중인 프로그램이 중단될 수 있습니다.',
            '노드 삭제',
          ],
          node: [
            '노드 ' + number + ' 기록을 지울까요?',
            '이 노드의 터미널 출력과 AI 컨텍스트를 삭제합니다. 마스터 기록은 유지됩니다.',
            '노드 기록 지우기',
          ],
          master: [
            '마스터 기록을 지울까요?',
            '이전 프롬프트와 실행 요약을 모두 지웁니다. 각 노드의 출력과 AI 작업 기억은 유지됩니다.',
            '마스터 기록 지우기',
          ],
          all: [
            '모든 기록을 지울까요?',
            '마스터 프롬프트, 모든 터미널의 출력, 실행 기록과 AI 작업 기억을 영구 삭제합니다. 숨겨진 노드도 포함됩니다.',
            '모든 기록 지우기',
          ],
        }
      : {
          session: [
            'Clear this session’s history?',
            'Permanently delete messages, commands, output, AI progress and usage history for this session.',
            'Clear history',
          ],
          delete: [
            'Delete node ' + number + '?',
            'Close this SSH session and remove the node. Running programs may be interrupted.',
            'Delete node',
          ],
          node: [
            'Clear node ' + number + ' history?',
            'Remove this terminal’s output and AI context. Master history stays intact.',
            'Clear node history',
          ],
          master: [
            'Clear Master history?',
            'Remove all previous prompts and run summaries. Terminal output and AI memory stay intact.',
            'Clear Master history',
          ],
          all: [
            'Clear all history?',
            'Permanently delete Master prompts, terminal output, job history and AI memory across Vibe Shell, including hidden nodes.',
            'Clear all history',
          ],
        }
  )[scope]
  modal.querySelector('.vsScope').textContent =
    scope === 'session'
      ? 'VIBE CODING  /  ' + number
      : 'VIBE SHELL  /  ' +
        (scope === 'node' || scope === 'delete' ? 'NODE ' + number : scope.toUpperCase())
  $('vibeConfirmTitle').textContent = title
  $('vibeConfirmText').textContent = detail
  modal.querySelector('.vsKept').textContent = ko()
    ? '✓ 파일, 작업 폴더, SSH 연결은 유지됩니다.'
    : '✓ Files, folders and SSH connections are preserved.'
  if (scope === 'delete')
    modal.querySelector('.vsKept').textContent = ko()
      ? '✓ 원격 파일, 작업 폴더와 다른 노드는 유지됩니다.'
      : '✓ Remote files, folders and other nodes stay intact.'
  if (scope === 'session')
    modal.querySelector('.vsKept').textContent = ko()
      ? '✓ 현재 세션, 작업 폴더, 파일, 노트와 다른 세션은 유지됩니다.'
      : '✓ Keep this session, workspace, files, notes and other sessions.'
  cancel.textContent = ko() ? '취소' : 'Cancel'
  apply.textContent = action
  modal.returnValue = ''
  cancel.onclick = () => modal.close('cancel')
  apply.onclick = () => modal.close('clear')
  return new Promise((resolve) => {
    modal.onclose = () => resolve(modal.returnValue === 'clear')
    modal.showModal()
    cancel.focus()
  })
}
