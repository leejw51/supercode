import init, * as consoleApi from '/console.js'

// Mount Leptos before attaching integrations that reference console elements.
await init()
window.consoleApi = consoleApi
for (const src of ['/ui.js', '/terminal.js', '/signer.js', '/app.js', '/library.js']) {
  await new Promise((resolve, reject) => {
    const script = document.createElement('script')
    script.onload = resolve
    script.onerror = reject
    script.src = src
    document.head.append(script)
  })
}
