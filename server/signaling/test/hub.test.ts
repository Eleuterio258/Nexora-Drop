import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import type { AddressInfo } from 'node:net';
import { after, before, test } from 'node:test';
import { WebSocket } from 'ws';
import { createApp } from '../src/app.ts';
import { iceServers, loadConfig } from '../src/config.ts';
import type { ServerMessage } from '../src/messages.ts';
import { networkKey } from '../src/network.ts';

let app: ReturnType<typeof createApp>;
let port: number;

before(async () => {
  app = createApp(loadConfig({ TRUST_PROXY_HOPS: '1', RELAY_MAX_MB: '1' }), '/nao/existe');
  await new Promise<void>((r) => app.server.listen(0, '127.0.0.1', r));
  port = (app.server.address() as AddressInfo).port;
});
after(() => app.close());

class Peer {
  id = '';
  readonly ws: WebSocket;
  private readonly inbox: (ServerMessage | Buffer)[] = [];
  private wake: (() => void) | null = null;
  constructor(ws: WebSocket) {
    this.ws = ws;
    ws.on('message', (d: Buffer, bin: boolean) => {
      this.inbox.push(bin ? d : (JSON.parse(d.toString()) as ServerMessage));
      this.wake?.();
    });
  }
  send(m: unknown) { this.ws.send(JSON.stringify(m)); }
  async next<T>(pick: (m: ServerMessage | Buffer) => T | undefined | false, ms = 2000): Promise<T> {
    const end = Date.now() + ms;
    for (;;) {
      while (this.inbox.length) {
        const r = pick(this.inbox.shift()!);
        if (r) return r;
      }
      const left = end - Date.now();
      if (left <= 0) throw new Error('mensagem não chegou');
      await new Promise<void>((r) => { this.wake = r; setTimeout(r, left); });
    }
  }
  type<K extends ServerMessage['t']>(t: K, ms?: number) {
    return this.next((m) => !Buffer.isBuffer(m) && m.t === t && (m as Extract<ServerMessage, { t: K }>), ms);
  }
}

async function connect(ip: string, name: string, visible = true): Promise<Peer> {
  const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`, { headers: { 'x-forwarded-for': ip } });
  const p = new Peer(ws);
  await new Promise((r, j) => { ws.once('open', r); ws.once('error', j); });
  p.send({ t: 'hello', token: randomBytes(32).toString('hex'), name, kind: 'phone', os: 'Android', visible });
  p.id = (await p.type('welcome')).id;
  return p;
}

test('só mostra dispositivos da mesma rede', async () => {
  const a = await connect('41.0.0.1', 'A');
  const b = await connect('41.0.0.1', 'B');
  const c = await connect('41.0.0.2', 'C');
  await a.next((m) => !Buffer.isBuffer(m) && m.t === 'peers' && m.peers.length === 1 && m.peers[0]!.id === b.id);
  assert.deepEqual((await c.type('peers')).peers, []);
  c.send({ t: 'signal', to: a.id, data: 1 });
  assert.equal((await c.type('error')).error, 'peer-unavailable');
});

test('um dispositivo oculto não aparece nem recebe sinais', async () => {
  const a = await connect('41.0.1.1', 'A');
  const b = await connect('41.0.1.1', 'B', false);
  assert.deepEqual((await b.type('peers')).peers, []);
  a.send({ t: 'signal', to: b.id, data: 1 });
  assert.equal((await a.type('error')).error, 'peer-unavailable');
});

test('o código liga redes diferentes e só serve uma vez', async () => {
  const a = await connect('41.0.2.1', 'A');
  const b = await connect('41.0.2.2', 'B');
  const c = await connect('41.0.2.3', 'C');
  a.send({ t: 'code-create' });
  const { code } = await a.type('code');
  assert.match(code, /^\d{6}$/);
  b.send({ t: 'code-join', code });
  assert.equal((await b.type('paired')).peer.id, a.id);
  assert.equal((await a.type('paired')).peer.id, b.id);
  c.send({ t: 'code-join', code });
  assert.equal((await c.type('error')).error, 'code-invalid');
  b.send({ t: 'signal', to: a.id, data: { ok: 1 } });
  assert.deepEqual((await a.type('signal')).data, { ok: 1 });
});

test('limita as tentativas de adivinhar códigos', async () => {
  const a = await connect('41.0.3.1', 'A');
  for (let i = 0; i < 10; i++) {
    a.send({ t: 'code-join', code: 'x' });
    assert.equal((await a.type('error')).error, 'code-invalid');
  }
  a.send({ t: 'code-join', code: 'x' });
  assert.equal((await a.type('error')).error, 'rate-limited');
});

test('reencaminha blocos com o remetente certo e respeita o limite', async () => {
  const a = await connect('41.0.4.1', 'A');
  const b = await connect('41.0.4.1', 'B');
  const frame = Buffer.concat([Buffer.from(b.id, 'hex'), Buffer.from('cifrado')]);
  a.ws.send(frame);
  const got = await b.next((m) => Buffer.isBuffer(m) && m);
  assert.equal(got.toString('hex', 0, 16), a.id);
  assert.equal(got.toString('utf8', 16), 'cifrado');
  const big = Buffer.concat([Buffer.from(b.id, 'hex'), Buffer.alloc(100_000)]);
  for (let i = 0; i < 12; i++) a.ws.send(big);
  assert.equal((await a.type('error')).error, 'relay-limit');
});

test('recusa páginas de outra origem', async () => {
  const ws = new WebSocket(`ws://127.0.0.1:${port}/ws`, { origin: 'https://outro.example' });
  await assert.rejects(new Promise((r, j) => { ws.once('open', r); ws.once('error', j); }));
});

test('agrupa redes', () => {
  assert.equal(networkKey('192.168.1.4'), networkKey('10.0.0.2'));
  assert.notEqual(networkKey('41.0.0.1'), networkKey('41.0.0.2'));
  assert.equal(networkKey('2001:db8:1:2::1'), networkKey('2001:db8:1:2:aaaa::9'));
  assert.notEqual(networkKey('2001:db8:1:2::1'), networkKey('2001:db8:1:3::1'));
});

test('credenciais TURN temporárias', () => {
  const [, turn] = iceServers(loadConfig({ TURN_URLS: 'turn:t.example', TURN_SECRET: 's' }), 'abc', 0);
  assert.equal(turn!.username, '43200:abc');
  assert.ok(turn!.credential);
});
