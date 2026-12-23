// Never intercept API, terminal, media or code assets. Only navigations get an offline page.
self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()))
self.addEventListener('fetch', (event) => {
  if (event.request.mode !== 'navigate' || new URL(event.request.url).pathname !== '/') return
  event.respondWith(
    fetch(event.request).catch(
      () =>
        new Response(
          '<meta name="viewport" content="width=device-width"><body style="font:18px system-ui;padding:12%;background:#0c1015;color:#eef"><h2>SUPERCODE</h2><p>Server offline</p><a style="color:#8af4cd" href="/">Reconnect</a>',
          { headers: { 'Content-Type': 'text/html;charset=utf-8', 'Cache-Control': 'no-store' } },
        ),
    ),
  )
})
