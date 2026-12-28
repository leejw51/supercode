const { Server } = require('ssh2')
const { generateKeyPairSync } = require('node:crypto')
const { privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
let assignedFailure = false
const server = new Server(
  { hostKeys: [privateKey.export({ format: 'pem', type: 'pkcs1' })] },
  (client) => {
    let example = ''
    let repaired = false,
      failedBuild = false,
      fail = false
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
              if (
                !body.includes('project=') &&
                (body.includes('> solution.rs') || body.includes("run='make test && make'"))
              ) {
                if (body.includes('> main.rs')) {
                  example = body.includes('MPSC:')
                    ? 'MPSC channel\nReceived 5 messages in order\nValues: [-3, 0, 4, 4, 8]'
                    : body.includes('Quicksort:')
                      ? 'Quicksort\nInput:  [5, -1, 5, 3, 0]\nSorted: [-1, 0, 3, 5, 5]'
                      : body.includes('Sliding window:')
                        ? 'Sliding window\nInput: [1, 4, 2, 10, 2]\nMaximum sum for size 3: 16'
                        : 'Binary tree inversion\nBefore: [4, 2, 1, 3, 7, 6, 9]\nAfter:  [4, 7, 9, 6, 2, 3, 1]'
                }
                const test = body.includes("run='make test && make'")
                if (
                  body.includes('> checks.rs') &&
                  (!body.includes('> Makefile') || !body.includes('> main.rs'))
                )
                  throw Error('Quick Start missing make targets')
                if (test && !failedBuild) {
                  failedBuild = true
                  stream.write('error[E0425]: missing function')
                  stream.exit(2)
                  stream.end()
                  return
                }
                stream.write(
                  test
                    ? 'test result: ok. 1 passed; 0 failed\n\nDemo output\n' +
                        example +
                        '\nAll example assertions passed.'
                    : 'written',
                )
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes("run='for f in Makefile")) {
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes("run='if [ -f Cargo.toml ]; then echo")) {
                stream.write('./demo\ncargo run\n')
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes('vibe-memory-v1.jsonl'))
                throw Error('Unexpected remote agent state')
              if (body.includes("run='uname -s")) {
                stream.write('Linux\nx86_64\ncargo\nCargo.toml\nprivate-ignored-marker\n')
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes("run='./demo'")) {
                stream.write('AI-RUN')
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes("run='rustc hello.rs -o hello && ./hello'")) {
                stream.write('Hello, world!')
                stream.exit(0)
                stream.end()
                return
              }
              if (body.includes("run='test -f Cargo.toml'")) {
                stream.exit(1)
                stream.end()
                return
              }
              if (body.includes("run='cargo test'"))
                throw Error('No Cargo manifest in this project')
              if (body.includes("run='inspect'")) throw Error('Phase name reached SSH')
              if (body.includes("run='pwd'") || body.includes("run='pwd && ls -la'")) {
                stream.write('project')
                stream.exit(0)
                stream.end()
                return
              }
              if (!assignedFailure) {
                assignedFailure = true
                fail = true
              }
              if (fail && !repaired) {
                repaired = body.includes("run='make fix'")
                stream.write(repaired ? 'fixed' : 'fixture failed')
                stream.exit(repaired ? 0 : 1)
                stream.end()
                return
              }
              if (body.includes("run='make export'")) {
                stream.write('test passed\nSUPERCODE_HANDOFF={"items":7}\n')
                stream.exit(0)
                stream.end()
                return
              }
              const ok =
                body.includes('sandbox-exec') &&
                body.includes('bwrap') &&
                body.includes("run='make test'") &&
                /terminal='[a-f0-9]{32}'/.test(body)
              stream.write(ok ? 'test passed' : 'unexpected worker input')
              stream.exit(ok ? 0 : 1)
              stream.end()
            })
            return
          }
          if (info.command.startsWith('exec /bin/sh -c '))
            return session.emit('shell', a, info.command.match(/'([a-f0-9]{32})'$/)?.[1])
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
          .on('shell', (a, id) => {
            const channel = a()
            channel.write(
              'Welcome to disposable SSH test\r\n\x1b]7;file://host/tmp/demo%20folder\x07\x1b]1337;SupercodePrompt=/mock-root\x07',
            )
            let input = ''
            channel.setEncoding('utf8')
            channel.on('data', (text) => {
              input += text
              if (input.endsWith('ffffff')) channel.write('pending-input')
              if (input.endsWith('ffffff-kept\r')) {
                channel.write('input-preserved\r\n\x1b]1337;SupercodePrompt=/mock-root\x07')
                input = ''
              }
              const project = input.match(
                /"\$HOME(\/\.supercode\/user\/[^/]+\/vibeshell\/([a-f0-9]{32}))"\r$/,
              )
              if (project) {
                if (id !== project[2]) throw Error('Wrong project node')
                channel.write(
                  '\r\n\x1b]1337;CurrentDir=/mock-root' +
                    project[1] +
                    '\x07\x1b]1337;SupercodePrompt=/mock-root\x07$ ',
                )
                input = ''
              }
              if (input.endsWith('&& pwd\r') && id) {
                const folder = input.match(
                  /"\$HOME(\/\.supercode\/user\/[^/]+\/vibeshell\/[a-f0-9]{32})"/,
                )?.[1]
                if (!folder?.endsWith('/' + id)) throw Error('Wrong GUID destination')
                channel.write(
                  '\r\n/mock-root' +
                    folder +
                    '\r\n\x1b]1337;CurrentDir=/mock-root' +
                    folder +
                    '\x07\x1b]1337;SupercodePrompt=/mock-root\x07',
                )
                input = ''
              }
              const inline = input.match(/inline-([01])-하이\r$/)
              if (inline) channel.write('\r\nOK-' + inline[1] + '\r\n')
              if (input.endsWith('folder-update'))
                setTimeout(
                  () => channel.write('\x1b]1337;CurrentDir=/tmp/after disconnect\x07'),
                  800,
                )
              if (input.endsWith('안녕하세요 🌐')) channel.write('한글 정상\r\n')
              if (input === '안녕하세요 🌐한글中文日本語하이 하이 Español العربية हिन्दी 🌏')
                channel.write('Unicode OK\r\n')
              if (input.endsWith('sudo su\r')) channel.write('\r\nPassword: ')
              if (input.includes('admin-only-42')) channel.write('Admin verified\r\n')
              if (input.includes('test-only-42')) channel.write('Approved login\r\n')
              if (input.endsWith('a'))
                channel.write('Verified input\r\n\x1b]1337;SupercodePrompt=/mock-root\x07')
            })
          })
      }),
    )
  },
)
server.listen(18849, '127.0.0.1')
module.exports = server
