const { Server } = require('ssh2')
const { generateKeyPairSync } = require('node:crypto')
const { privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const server = new Server(
  { hostKeys: [privateKey.export({ format: 'pem', type: 'pkcs1' })] },
  (client) => {
    let repaired = false
    client.on('authentication', (ctx) =>
      ctx.method === 'password' && ctx.password === 'test-only-42'
        ? ctx.accept()
        : ctx.reject(['password']),
    )
    client.on('ready', () =>
      client.on('session', (accept) => {
        const session = accept()
        session.on('exec', (a, r, info) => {
          if (info.command === 'exec /bin/bash --noprofile --norc -s') {
            const stream = a()
            let body = ''
            stream.on('data', (buf) => (body += buf.toString()))
            stream.on('end', () => {
              if (body.includes("work='/project-0'") && !repaired) {
                repaired = body.includes("run='make fix'")
                stream.write(repaired ? 'fixed' : 'fixture failed')
                stream.exit(repaired ? 0 : 1)
                stream.end()
                return
              }
              const ok =
                body.includes('sandbox-exec') &&
                body.includes('bwrap') &&
                body.includes("run='make test'") &&
                /work='\/project-[01]'/.test(body)
              stream.write(ok ? 'test passed' : 'unexpected worker input')
              stream.exit(ok ? 0 : 1)
              stream.end()
            })
            return
          }
          const marker = info.command.match(/SC-SUDO-[a-f0-9]+:/)?.[0]
          if (!marker) return r()
          const c = a()
          c.write(marker)
          c.on('data', (buf) => {
            if (buf.toString().includes('admin-only-42')) c.write('Admin verified')
          })
        })
        session
          .on('pty', (a) => a())
          .on('shell', (a) => {
            const channel = a()
            channel.write(
              'Welcome to disposable SSH test\r\n\x1b]7;file://host/tmp/demo%20folder\x07',
            )
            let input = ''
            channel.setEncoding('utf8')
            channel.on('data', (text) => {
              input += text
              if (input.endsWith('안녕하세요 🌐')) channel.write('한글 정상\r\n')
              if (input === '안녕하세요 🌐한글中文日本語하이 하이 Español العربية हिन्दी 🌏')
                channel.write('Unicode OK\r\n')
              if (input.endsWith('sudo su\r')) channel.write('\r\nPassword: ')
              if (input.includes('test-only-42')) channel.write('Approved login\r\n')
              if (input.endsWith('a')) channel.write('Verified input\r\n')
            })
          })
      }),
    )
  },
)
server.listen(18849, '127.0.0.1')
module.exports = server
