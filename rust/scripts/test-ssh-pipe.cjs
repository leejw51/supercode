// Private OpenSSH ProxyCommand peer. No listening socket, agent or disk keys.
const { Server } = require('ssh2')
const { generateKeyPairSync } = require('node:crypto')
const { Duplex } = require('node:stream')
const { spawn } = require('node:child_process')
const { privateKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const home = process.env.VIBE_FIXTURE_HOME
if (!home || !require('node:path').isAbsolute(home) || process.stdin.isTTY) process.exit(1)
const peer = new Server(
  { hostKeys: [privateKey.export({ format: 'pem', type: 'pkcs1' })] },
  (client) => {
    client.on('authentication', (ctx) =>
      ctx.method === 'none' && ctx.username === 'fixture' ? ctx.accept() : ctx.reject(),
    )
    client.on('ready', () => {
      client.on('session', (accept) => {
        accept().on('exec', (open, reject, info) => {
          if (info.command !== 'exec /bin/bash --noprofile --norc -s') return reject()
          const stream = open()
          const proc = spawn('/bin/bash', ['--noprofile', '--norc', '-s'], {
            cwd: home,
            env: { HOME: home, PATH: '/usr/bin:/bin' },
          })
          stream.pipe(proc.stdin)
          proc.stdout.pipe(stream, { end: false })
          proc.stderr.pipe(stream.stderr, { end: false })
          stream.on('close', () => {
            if (proc.exitCode === null) proc.kill()
          })
          proc.on('close', (code) => {
            if (stream.destroyed) return
            stream.exit(code ?? 125)
            stream.end()
          })
        })
      })
    })
  },
)
peer.injectSocket(Duplex.from({ readable: process.stdin, writable: process.stdout }))
