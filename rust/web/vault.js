// The server sees opaque slots and wrapped per-record keys. No login proof is key material.
const utf = (s) => new TextEncoder().encode(s)
const b64 = (data) => btoa(String.fromCharCode(...new Uint8Array(data)))
const bytes = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0))
const aes = { name: 'AES-GCM', length: 256 }

export async function vaultRoot(raw) {
  try {
    return await crypto.subtle.importKey('raw', raw, 'HKDF', false, ['deriveKey'])
  } finally {
    raw.fill(0)
  }
}

export async function credential(root, wallet, { user, host, port }, purpose = 'password') {
  const context = utf(
    JSON.stringify(['supercode/ssh/v1', wallet, user, host.toLowerCase(), port, purpose]),
  )
  const salt = await crypto.subtle.digest('SHA-256', context)
  const slot = Array.from(new Uint8Array(salt), (n) => n.toString(16).padStart(2, '0')).join('')
  return slotKey(root, slot)
}
export async function slotKey(root, slot) {
  if (!/^[0-9a-f]{64}$/.test(slot)) throw Error('Invalid vault slot')
  const context = utf('supercode/ssh/entry/v1/' + slot)
  const salt = Uint8Array.from(slot.match(/../g), (v) => parseInt(v, 16))
  const wrapping = await crypto.subtle.deriveKey(
    {
      name: 'HKDF',
      hash: 'SHA-256',
      salt,
      info: utf('supercode/ssh/wrap/v1'),
    },
    root,
    { name: 'AES-KW', length: 256 },
    false,
    ['wrapKey', 'unwrapKey'],
  )
  return {
    slot,
    async seal(password) {
      const key = await crypto.subtle.generateKey(aes, true, ['encrypt', 'decrypt'])
      const wrapped = await crypto.subtle.wrapKey('raw', key, wrapping, 'AES-KW')
      const iv = crypto.getRandomValues(new Uint8Array(12))
      const plain = utf(password)
      try {
        const data = await crypto.subtle.encrypt(
          { name: aes.name, iv, additionalData: context },
          key,
          plain,
        )
        return { wrapped: b64(wrapped), iv: b64(iv), ciphertext: b64(data) }
      } finally {
        plain.fill(0)
      }
    },
    async open(entry) {
      if (entry.format !== 1 || entry.slot !== slot) throw Error('Incorrect vault record')
      const key = await crypto.subtle.unwrapKey(
        'raw',
        bytes(entry.wrapped),
        wrapping,
        'AES-KW',
        aes,
        false,
        ['decrypt'],
      )
      const plain = new Uint8Array(
        await crypto.subtle.decrypt(
          {
            name: aes.name,
            iv: bytes(entry.iv),
            additionalData: context,
          },
          key,
          bytes(entry.ciphertext),
        ),
      )
      try {
        return new TextDecoder('utf-8', { fatal: true }).decode(plain)
      } finally {
        plain.fill(0)
      }
    },
  }
}
