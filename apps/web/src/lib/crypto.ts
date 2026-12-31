/**
 * Cifra de ponta a ponta entre dois navegadores. Usa bibliotecas em JavaScript, e não
 * `crypto.subtle`, porque este só existe em HTTPS e a aplicação também corre em http://192.168.x.x.
 */
import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { x25519 } from '@noble/curves/ed25519.js';
import { blake3 } from '@noble/hashes/blake3.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, concatBytes, hexToBytes, utf8ToBytes } from '@noble/hashes/utils.js';

/** 64 palavras curtas e fáceis de distinguir em voz alta: 6 bits cada. */
const WORDS = (
  'água amigo areia arroz avião azul banco barco bola bosque braço cabra caju café caneta carro ' +
  'casa chave chuva coco copo corda dado dente disco escada escola espelho estrela faca farol festa ' +
  'flor fogo folha gato gelo girafa igreja ilha janela jornal lago leão livro lua mala manga ' +
  'mapa mesa milho moeda navio ninho nuvem olho ovo pão pedra peixe ponte porta rádio sino'
).split(' ');

export const randomHex = (bytes: number) => bytesToHex(crypto.getRandomValues(new Uint8Array(bytes)));

export interface KeyPair {
  secret: Uint8Array;
  publicHex: string;
}

export function newKeyPair(): KeyPair {
  const secret = x25519.utils.randomSecretKey();
  return { secret, publicHex: bytesToHex(x25519.getPublicKey(secret)) };
}

/** Quem inicia compromete-se com a sua chave antes de ver a do outro, para ninguém poder procurar chaves com as mesmas palavras. */
export const commitment = (publicHex: string) => bytesToHex(blake3(hexToBytes(publicHex)));

export interface SessionKeys {
  send: Uint8Array;
  receive: Uint8Array;
  words: string[];
}

export function deriveKeys(own: KeyPair, peerHex: string, initiator: boolean, sid: string): SessionKeys {
  const shared = x25519.getSharedSecret(own.secret, hexToBytes(peerHex));
  const [a, b] = initiator ? [own.publicHex, peerHex] : [peerHex, own.publicHex];
  const info = concatBytes(utf8ToBytes('nexora-drop/web/1'), hexToBytes(a), hexToBytes(b));
  const okm = hkdf(sha256, shared, hexToBytes(sid), info, 68);
  const ab = okm.slice(0, 32);
  const ba = okm.slice(32, 64);
  return {
    send: initiator ? ab : ba,
    receive: initiator ? ba : ab,
    words: Array.from(okm.slice(64), (byte) => WORDS[byte & 63]!),
  };
}

/** Contador implícito: um bloco perdido, repetido ou trocado de ordem falha a autenticação. */
class Counter {
  private n = 0;
  next(): Uint8Array {
    const nonce = new Uint8Array(12);
    const view = new DataView(nonce.buffer);
    view.setUint32(4, Math.floor(this.n / 2 ** 32));
    view.setUint32(8, this.n >>> 0);
    this.n++;
    return nonce;
  }
}

export class SecureChannel {
  private readonly out = new Counter();
  private readonly in = new Counter();
  private readonly keys: SessionKeys;
  constructor(keys: SessionKeys) {
    this.keys = keys;
  }
  seal(plain: Uint8Array): Uint8Array {
    return chacha20poly1305(this.keys.send, this.out.next()).encrypt(plain);
  }
  /** Lança se o bloco tiver sido alterado. */
  open(sealed: Uint8Array): Uint8Array {
    return chacha20poly1305(this.keys.receive, this.in.next()).decrypt(sealed);
  }
}
