// FitAddon parses computed sizes. Under display:none, "100%" can be
// mistaken for 100px and that tiny grid is then sent to the remote PTY.
export function fitVisible(panel, fit) {
  if (panel.clientWidth && panel.clientHeight) fit.fit()
}

export function watchGridSize(panel, term, fit) {
  // A layout box stays in logical pixels while the grid camera zooms.
  // xterm can publish new cell metrics after the panel becomes visible.
  let frame
  const observer = new ResizeObserver(() => {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => fitVisible(panel, fit))
  })
  observer.observe(panel)
  observer.observe(term.element.querySelector('.xterm-screen'))
  fitVisible(panel, fit)
  return () => {
    observer.disconnect()
    cancelAnimationFrame(frame)
  }
}
