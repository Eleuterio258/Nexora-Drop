import { createHash, randomInt } from 'node:crypto';
import type { WebSocket, RawData } from 'ws';
import { iceServers, type Config } from './config.ts';
import { CLOSE_REPLACED, RELAY_ID_BYTES, type ClientMessage, type DeviceKind, type PeerInfo, type ServerMessage } from './messages.ts';

const RECONNECT_GRACE_MS = 5_000;
const PAIR_MEMORY_MS = 30 * 60_000;
const MAX_PEERS_LISTED = 50;
const MAX_PAIRS = 50;
const RELAY_HIGH_WATER = 4 * 1024 * 1024;
const RELAY_LOW_WATER = 1024 * 1024;
const MAX_JSON_BYTES = 64 * 1024;
const JOIN_ATTEMPTS_PER_MINUTE = 10;
const HEARTBEAT_MS = 25_000;

interface Device extends PeerInfo {
  ws: WebSocket | null;
  network: string | null;
  visible: boolean;
  goneTimer: NodeJS.Timeout | null;
  relayUsed: Map<string, number>;
  /** Ligações em pausa até este dispositivo escoar os dados pendentes. */
  blocked: Set<WebSocket>;
}

/** Balde de fichas: `rate` por segundo, com acumulação até `burst`. */
class Bucket {
  private tokens: number;
  private last = Date.now();
  private readonly rate: number;
  private readonly burst: number;
  constructor(rate: number, burst: number) {
    this.rate = rate;
    this.burst = burst;
    this.tokens = burst;
  }
  take(): boolean {
    const now = Date.now();
    this.tokens = Math.min(this.burst, this.tokens + ((now - this.last) / 1000) * this.rate);
    this.last = now;
    if (this.tokens < 1) return false;
    this.tokens -= 1;
    return true;
  }
}

const cleanText = (v: unknown, max: number) =>
  typeof v === 'string' ? v.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, '').trim().slice(0, max) : '';

export class Hub {
  private readonly config: Config;
  private readonly shareOrigin: string | null;
  private readonly devices = new Map<string, Device>();
  private readonly networks = new Map<string, Set<Device>>();
  private readonly pairs = new Map<string, Map<string, number>>();
  private readonly codes = new Map<string, { id: string; expires: number }>();
  private readonly codeOf = new Map<string, string>();
  private readonly joinAttempts = new Map<string, { count: number; reset: number }>();
  private readonly connections = new Map<string, number>();
  private readonly alive = new WeakMap<WebSocket, boolean>();
  private readonly sockets = new Set<WebSocket>();
  private readonly dirty = new Set<string>();
  private flushTimer: NodeJS.Timeout | null = null;
  private readonly heartbeat: NodeJS.Timeout;
  private epoch = 0;

  constructor(config: Config, shareOrigin: string | null) {
    this.config = config;
    this.shareOrigin = shareOrigin;
    this.heartbeat = setInterval(() => this.sweep(), HEARTBEAT_MS);
    this.heartbeat.unref();
  }

  /** `ipKey` serve para limites; `network` é null quando não se sabe em que rede está. */
  accept(ws: WebSocket, ipKey: string, network: string | null): void {
    const open = this.connections.get(ipKey) ?? 0;
    if (open >= this.config.maxConnectionsPerIp) return ws.close(1013, 'demasiadas ligações');
    this.connections.set(ipKey, open + 1);
    this.sockets.add(ws);
    this.alive.set(ws, true);
    const bucket = new Bucket(50, 250);
    let device: Device | null = null;
    const helloTimer = setTimeout(() => device ?? ws.close(1008, 'sem apresentação'), 10_000);

    ws.on('pong', () => this.alive.set(ws, true));
    ws.on('error', () => ws.terminate());
    ws.on('message', (raw: RawData, isBinary: boolean) => {
      this.alive.set(ws, true);
      const buf = raw as Buffer;
      if (isBinary) {
        if (device) this.relay(device, ws, buf);
        return;
      }
      if (buf.length > MAX_JSON_BYTES || !bucket.take()) return ws.close(1008, 'limite excedido');
      let msg: ClientMessage;
      try {
        msg = JSON.parse(buf.toString('utf8')) as ClientMessage;
      } catch {
        return ws.close(1007, 'mensagem inválida');
      }
      if (msg === null || typeof msg !== 'object') return ws.close(1007, 'mensagem inválida');
      if (!device) {
        device = msg.t === 'hello' ? this.hello(ws, network, msg) : null;
        if (!device) ws.close(1008, 'apresentação inválida');
        return;
      }
      this.handle(device, ipKey, msg);
    });
    ws.on('close', () => {
      clearTimeout(helloTimer);
      this.sockets.delete(ws);
      const left = (this.connections.get(ipKey) ?? 1) - 1;
      if (left > 0) this.connections.set(ipKey, left);
      else this.connections.delete(ipKey);
      if (device && device.ws === ws) this.disconnected(device);
    });
  }

  close(): void {
    clearInterval(this.heartbeat);
    if (this.flushTimer) clearTimeout(this.flushTimer);
    for (const d of this.devices.values()) if (d.goneTimer) clearTimeout(d.goneTimer);
    for (const ws of this.sockets) ws.terminate();
  }

  private send(d: Device, msg: ServerMessage): void {
    if (d.ws?.readyState === 1) d.ws.send(JSON.stringify(msg));
  }

  private hello(ws: WebSocket, network: string | null, msg: Extract<ClientMessage, { t: 'hello' }>): Device | null {
    if (typeof msg.token !== 'string' || !/^[0-9a-f]{64}$/.test(msg.token)) return null;
    // O identificador público deriva do token, por isso ninguém pode assumir o de outro dispositivo.
    const id = createHash('sha256').update(msg.token).digest('hex').slice(0, RELAY_ID_BYTES * 2);
    const kinds: DeviceKind[] = ['phone', 'tablet', 'computer'];
    const previous = this.devices.get(id);
    if (previous) {
      if (previous.goneTimer) clearTimeout(previous.goneTimer);
      this.unblock(previous);
      this.leaveNetwork(previous);
      previous.ws?.close(CLOSE_REPLACED, 'substituída');
      previous.ws = null;
    }
    const device: Device = {
      id,
      name: cleanText(msg.name, 40) || 'Dispositivo',
      kind: kinds.includes(msg.kind) ? msg.kind : 'computer',
      os: cleanText(msg.os, 24),
      epoch: ++this.epoch,
      ws,
      network,
      visible: msg.visible === true,
      goneTimer: null,
      relayUsed: new Map(),
      blocked: new Set(),
    };
    this.devices.set(id, device);
    this.joinNetwork(device);
    this.send(device, {
      t: 'welcome',
      id,
      iceServers: iceServers(this.config, id),
      relayMaxBytes: this.config.relayMaxBytes,
      shareOrigin: this.shareOrigin,
    });
    this.touch(device);
    return device;
  }

  private handle(d: Device, ipKey: string, msg: ClientMessage): void {
    switch (msg.t) {
      case 'update':
        this.touch(d); // quem o via antes
        d.name = cleanText(msg.name, 40) || d.name;
        this.leaveNetwork(d);
        d.visible = msg.visible === true;
        this.joinNetwork(d);
        this.touch(d);
        break;
      case 'code-create':
        this.createCode(d);
        break;
      case 'code-join':
        this.joinCode(d, ipKey, msg.code);
        break;
      case 'signal': {
        const target = typeof msg.to === 'string' ? this.devices.get(msg.to) : undefined;
        if (!target || !this.canReach(d, target)) {
          return this.send(d, { t: 'error', error: 'peer-unavailable', peer: String(msg.to).slice(0, 32) });
        }
        this.send(target, { t: 'signal', from: d.id, data: msg.data });
        break;
      }
    }
  }

  private createCode(d: Device): void {
    const now = Date.now();
    const old = this.codeOf.get(d.id);
    if (old) this.codes.delete(old);
    let code: string;
    do code = String(randomInt(0, 1_000_000)).padStart(6, '0');
    while ((this.codes.get(code)?.expires ?? 0) > now);
    this.codes.set(code, { id: d.id, expires: now + this.config.codeTtlMs });
    this.codeOf.set(d.id, code);
    this.send(d, { t: 'code', code, ttlMs: this.config.codeTtlMs });
  }

  private joinCode(d: Device, ipKey: string, raw: unknown): void {
    const now = Date.now();
    let attempts = this.joinAttempts.get(ipKey);
    if (!attempts || attempts.reset < now) this.joinAttempts.set(ipKey, (attempts = { count: 0, reset: now + 60_000 }));
    if (attempts.count >= JOIN_ATTEMPTS_PER_MINUTE) return this.send(d, { t: 'error', error: 'rate-limited' });

    const code = typeof raw === 'string' ? raw : '';
    const entry = this.codes.get(code);
    const owner = entry && entry.expires > now ? this.devices.get(entry.id) : undefined;
    if (!owner?.ws) {
      attempts.count++; // só as tentativas falhadas contam
      return this.send(d, { t: 'error', error: 'code-invalid' });
    }
    if (owner === d) return this.send(d, { t: 'error', error: 'code-own' });

    this.codes.delete(code); // cada código serve uma única vez
    this.codeOf.delete(owner.id);
    this.pair(d.id, owner.id);
    this.pair(owner.id, d.id);
    this.send(d, { t: 'paired', peer: this.info(owner) });
    this.send(owner, { t: 'paired', peer: this.info(d) });
    this.markDirty(d.id);
    this.markDirty(owner.id);
  }

  private pair(a: string, b: string): void {
    const map = this.pairs.get(a) ?? new Map<string, number>();
    map.delete(b);
    map.set(b, Date.now());
    if (map.size > MAX_PAIRS) map.delete(map.keys().next().value!);
    this.pairs.set(a, map);
  }

  private canReach(a: Device, b: Device): boolean {
    if (a === b) return false;
    if (this.pairs.get(a.id)?.has(b.id) && this.pairs.get(b.id)?.has(a.id)) return true;
    return a.visible && b.visible && a.network !== null && a.network === b.network;
  }

  /** Reencaminha um bloco já cifrado de ponta a ponta. Nada é guardado em disco. */
  private relay(from: Device, ws: WebSocket, frame: Buffer): void {
    if (frame.length <= RELAY_ID_BYTES) return;
    const target = this.devices.get(frame.toString('hex', 0, RELAY_ID_BYTES));
    if (!target?.ws || target.ws.readyState !== 1 || !this.canReach(from, target)) return;
    const used = (from.relayUsed.get(target.id) ?? 0) + frame.length;
    if (used > this.config.relayMaxBytes) return this.send(from, { t: 'error', error: 'relay-limit', peer: target.id });
    from.relayUsed.set(target.id, used);

    const out = Buffer.from(frame);
    out.write(from.id, 0, 'hex');
    const socket = target.ws;
    socket.send(out, { binary: true }, () => {
      if (socket.bufferedAmount < RELAY_LOW_WATER) this.unblock(target);
    });
    if (socket.bufferedAmount > RELAY_HIGH_WATER) {
      ws.pause();
      target.blocked.add(ws);
    }
  }

  private unblock(d: Device): void {
    for (const ws of d.blocked) ws.resume();
    d.blocked.clear();
  }

  private disconnected(d: Device): void {
    d.ws = null;
    this.unblock(d);
    // Pequena tolerância: ao abrir o selector de ficheiros, os telemóveis cortam a ligação por instantes.
    d.goneTimer = setTimeout(() => {
      this.touch(d);
      this.leaveNetwork(d);
      this.devices.delete(d.id);
      const code = this.codeOf.get(d.id);
      if (code) this.codes.delete(code);
      this.codeOf.delete(d.id);
    }, RECONNECT_GRACE_MS);
    d.goneTimer.unref();
  }

  private joinNetwork(d: Device): void {
    if (!d.visible || d.network === null) return;
    const set = this.networks.get(d.network) ?? new Set<Device>();
    set.add(d);
    this.networks.set(d.network, set);
  }

  private leaveNetwork(d: Device): void {
    if (d.network === null) return;
    const set = this.networks.get(d.network);
    set?.delete(d);
    if (set?.size === 0) this.networks.delete(d.network);
  }

  private info(d: Device): PeerInfo {
    return { id: d.id, name: d.name, kind: d.kind, os: d.os, epoch: d.epoch };
  }

  /** Marca para actualização o dispositivo e todos os que o vêem. */
  private touch(d: Device): void {
    this.markDirty(d.id);
    if (d.visible && d.network !== null) for (const other of this.networks.get(d.network) ?? []) this.markDirty(other.id);
    for (const id of this.pairs.get(d.id)?.keys() ?? []) this.markDirty(id);
  }

  private markDirty(id: string): void {
    this.dirty.add(id);
    this.flushTimer ??= setTimeout(() => {
      this.flushTimer = null;
      const ids = [...this.dirty];
      this.dirty.clear();
      for (const dirtyId of ids) {
        const d = this.devices.get(dirtyId);
        if (d?.ws) this.send(d, { t: 'peers', peers: this.peersOf(d) });
      }
    }, 60);
  }

  private peersOf(d: Device): PeerInfo[] {
    const found = new Set<Device>();
    for (const id of this.pairs.get(d.id)?.keys() ?? []) {
      const p = this.devices.get(id);
      if (p && this.canReach(d, p)) found.add(p);
    }
    if (d.visible && d.network !== null) {
      for (const p of this.networks.get(d.network) ?? []) {
        if (found.size >= MAX_PEERS_LISTED) break;
        if (p !== d) found.add(p);
      }
    }
    return [...found].map((p) => this.info(p));
  }

  private sweep(): void {
    const now = Date.now();
    for (const ws of this.sockets) {
      if (ws.isPaused) continue; // em pausa por nossa causa: não consegue responder
      if (!this.alive.get(ws)) {
        ws.terminate();
        continue;
      }
      this.alive.set(ws, false);
      if (ws.readyState === 1) ws.ping();
    }
    for (const [code, entry] of this.codes) if (entry.expires < now) this.codes.delete(code);
    for (const [key, a] of this.joinAttempts) if (a.reset < now) this.joinAttempts.delete(key);
    for (const [id, map] of this.pairs) {
      for (const [other, since] of map) {
        if (!this.devices.has(id) || !this.devices.has(other)) {
          if (now - since > PAIR_MEMORY_MS) map.delete(other);
        } else map.set(other, now);
      }
      if (map.size === 0) this.pairs.delete(id);
    }
  }
}
