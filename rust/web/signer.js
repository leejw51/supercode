import { hkdf } from '@noble/hashes/hkdf.js'
import { sha256 } from '@noble/hashes/sha2.js'
import { ml_dsa65 } from '@noble/post-quantum/ml-dsa.js'
import { HDKey } from '@scure/bip32'
import { generateMnemonic, mnemonicToSeedSync, validateMnemonic } from '@scure/bip39'
import { wordlist } from '@scure/bip39/wordlists/english.js'
import { secp256k1 } from '@noble/curves/secp256k1.js'
import { keccak_256, sha3_256 } from '@noble/hashes/sha3.js'
import { bytesToHex, concatBytes, utf8ToBytes as utf } from '@noble/hashes/utils.js'
const b64 = (b) => btoa(String.fromCharCode(...b))
export function sign(words, challenge, receiveVault) {
  words = words.trim().toLowerCase().replace(/\s+/g, ' ')
  if (!validateMnemonic(words, wordlist)) throw Error('Check the words and their order.')
  const seed = mnemonicToSeedSync(words),
    master = HDKey.fromMasterSeed(seed)
  const key = master.derive("m/44'/60'/0'/0/0")
  const address =
    '0x' + bytesToHex(keccak_256(secp256k1.getPublicKey(key.privateKey, false).slice(1)).slice(-20))
  const root = sha3_256(concatBytes(utf('fruit-pq/root/v1'), seed, utf(address)))
  const xi = sha3_256(concatBytes(utf('fruit-pq/ml-dsa-65/login/v1'), root))
  const pair = ml_dsa65.keygen(xi)
  try {
    const msg = utf(challenge + '\nML-DSA-65: ' + bytesToHex(sha3_256(pair.publicKey)))
    const digest = keccak_256(concatBytes(utf('\x19Ethereum Signed Message:\n' + msg.length), msg))
    const sig = secp256k1.sign(digest, key.privateKey, { prehash: false, format: 'recovered' })
    // Domain-separated from login keys. The callback stays local and is never part of the proof.
    receiveVault?.(address, hkdf(sha256, seed, utf(address), utf('supercode/ssh/vault/v1'), 32))
    return {
      challenge,
      key: b64(pair.publicKey),
      wallet: b64(concatBytes(sig.slice(1), sig.slice(0, 1))),
      proof: b64(
        ml_dsa65.sign(msg, pair.secretKey, {
          context: utf('supercode/login/v1'),
          extraEntropy: false,
        }),
      ),
    }
  } finally {
    for (const b of [seed, root, xi, pair.secretKey]) b.fill(0)
    key.wipePrivateData()
    master.wipePrivateData()
  }
}
if (typeof window !== 'undefined') {
  window.sign = sign
  window.newWallet = () => generateMnemonic(wordlist, 256)
}
