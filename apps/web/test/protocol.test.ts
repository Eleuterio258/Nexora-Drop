import assert from 'node:assert/strict';
import { test } from 'node:test';
import { commitment, deriveKeys, newKeyPair, randomHex, SecureChannel } from '../src/lib/crypto.ts';
import { encodeChunk, encodeControl, FrameDecoder, safePath, validateOffer, type Control } from '../src/lib/protocol.ts';

function session() {
  const a = newKeyPair(), b = newKeyPair(), sid = randomHex(16);
  return { a, b, ka: deriveKeys(a, b.publicHex, true, sid), kb: deriveKeys(b, a.publicHex, false, sid) };
}

test('os dois lados chegam às mesmas chaves e palavras', () => {
  const { a, ka, kb } = session();
  assert.deepEqual(ka.send, kb.receive);
  assert.deepEqual(ka.receive, kb.send);
  assert.deepEqual(ka.words, kb.words);
  assert.equal(ka.words.filter(Boolean).length, 4);
  assert.match(commitment(a.publicHex), /^[0-9a-f]{64}$/);
});

test('rejeita blocos alterados, repetidos ou fora de ordem', () => {
  const { ka, kb } = session();
  const tx = new SecureChannel(ka);
  const one = tx.seal(new Uint8Array([1])), two = tx.seal(new Uint8Array([2]));
  assert.throws(() => new SecureChannel(kb).open(two));
  const rx = new SecureChannel(kb);
  assert.deepEqual([...rx.open(one)], [1]);
  assert.throws(() => rx.open(one));
  const bad = new Uint8Array(one);
  bad[0]! ^= 1;
  assert.throws(() => new SecureChannel(kb).open(bad));
});

test('divide e junta ofertas grandes', () => {
  const msg: Control = { t: 'offer', id: 1, files: Array.from({ length: 4000 }, (_, i) => ({ path: `pasta/ção ${i}.txt`, size: i, type: 'text/plain' })) };
  const frames = encodeControl(msg);
  assert.ok(frames.length > 1 && frames.every((f) => f.length < 65_000));
  const d = new FrameDecoder();
  const last = frames.map((f) => d.push(f)).at(-1);
  assert.deepEqual(last, { kind: 'control', msg });
  assert.deepEqual(d.push(encodeChunk(7, new Uint8Array([9]))), { kind: 'chunk', id: 7, data: new Uint8Array([9]) });
});

test('nomes recebidos nunca saem da pasta', () => {
  assert.equal(safePath('../../etc/passwd'), 'etc/passwd');
  assert.equal(safePath('C:\\Windows\\a.txt'), 'C_/Windows/a.txt');
  assert.equal(safePath('/..//.'), 'ficheiro');
  assert.equal(safePath('con.txt'), '_con.txt');
  assert.equal(safePath('férias/praia.jpg'), 'férias/praia.jpg');
});

test('valida ofertas', () => {
  assert.equal(validateOffer([]), null);
  assert.equal(validateOffer([{ path: 'a', size: -1 }]), null);
  assert.equal(validateOffer([{ path: 'a', size: 1.5 }]), null);
  assert.deepEqual(validateOffer([{ path: 'a.txt', size: 1 }, { path: 'A.txt', size: 2 }])!.map((f) => f.path), ['a.txt', 'A (2).txt']);
});
