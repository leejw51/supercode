export const families = {
  Korean: [
    'Galmuri11',
    'GalmuriMono11',
    'NeoDunggeunmo',
    'NeoDunggeunmo Code',
    'MSX1 Korean',
    'Unifont',
    'Nanum Gothic',
    'Nanum Myeongjo',
    'Jua',
    'Gaegu',
    'Do Hyeon',
  ],
  Code: [
    'Courier New Bold',
    'Fira Code',
    'Source Code Pro',
    'Cascadia Code',
    'Hack',
    'Inconsolata',
    'Roboto Mono',
    'Ubuntu Mono',
    'Space Mono',
    'Iosevka',
    'IBM Plex Mono',
    'Fantasque Sans Mono',
    'Victor Mono',
    'Monaspace Radon',
    'Comic Mono',
  ],
  Retro: [
    'PR Number 3',
    'Topaz Unicode',
    'Web437 IBM VGA 8x16',
    'Pet Me 64',
    'Web437 IBM EGA 8x14',
    'Web437 IBM CGA',
    'Web437 IBM MDA',
    'Web437 Tandy1K-II 200L',
    'Web437 Amstrad PC',
    'Web437 IBM 3270pc',
    'Press Start 2P',
    'VT323',
  ],
  Sans: [
    'Nunito Sans',
    'Atkinson Hyperlegible Next',
    'DM Sans',
    'Geist',
    'IBM Plex Sans',
    'Instrument Sans',
    'Space Grotesk',
    'Barlow Condensed',
  ],
  Serif: ['Lora', 'Newsreader', 'Fraunces'],
  Rounded: ['Nunito', 'Fredoka', 'Baloo 2'],
}
const mono = new Set([
  ...families.Code,
  ...families.Retro,
  'GalmuriMono11',
  'NeoDunggeunmo Code',
  'Unifont',
  'MSX1 Korean',
])
export function typography(get, save) {
  const sshFallback = 'ui-monospace,Menlo,Consolas,"GalmuriMono11","Unifont",monospace'
  for (const target of ['web', 'ssh']) {
    const pick = get(target + 'Font')
    for (const [name, faces] of Object.entries(families)) {
      const group = document.createElement('optgroup')
      group.label = name
      for (const face of faces) {
        if (target === 'ssh' && !mono.has(face)) continue
        group.append(new Option(face, face))
      }
      if (group.children.length) pick.append(group)
    }
    function update() {
      const family = pick.value,
        size = Number(get(target + 'Size').value)
      const stack =
        (family ? '"' + family + '",' : '') +
        (target === 'ssh' ? sshFallback : 'system-ui,sans-serif')
      get(target + 'Sample').style.font = size + 'px/1.65 ' + stack
      get(target + 'Px').textContent = size + ' px'
      return { family, size, stack }
    }
    pick.onchange = get(target + 'Size').oninput = update
    get(target + 'Save').onclick = () => {
      const { family, size } = update()
      save({ [target + 'Font']: family, [target + 'Size']: size })
      get(target + 'Sheet').close()
    }
    get(target + 'Choose').onclick = () => {
      get(target + 'Sheet').showModal()
      window.slideIn(get(target + 'Sheet'))
    }
    get(target + 'Sheet').onclose = () => restore()
  }
  let current = {}
  function restore() {
    for (const target of ['web', 'ssh']) {
      const pick = get(target + 'Font')
      pick.value = current[target + 'Font'] || ''
      if (pick.selectedIndex < 0) pick.selectedIndex = 0
      get(target + 'Size').value = current[target + 'Size'] || (target === 'web' ? 15 : 14)
      const { family, size, stack } = pick.onchange()
      if (target === 'ssh') {
        window.sshFont = stack
        window.sshSize = size
        document.fonts
          .load(size + 'px ' + stack, '한글 MW')
          .then(() => window.restyleSSH?.())
          .catch(() => {})
      } else {
        const style = document.documentElement.style
        style.setProperty('--ui', stack)
        style.setProperty('--reading', size + 'px')
        if (family) style.setProperty('--mono', '"' + family + '",monospace')
        else style.removeProperty('--mono')
      }
    }
    window.restyleSSH?.()
  }
  return (values) => {
    current = values
    restore()
  }
}
