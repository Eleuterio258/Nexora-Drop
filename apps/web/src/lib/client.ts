import { createBLAKE3 } from 'hash-wasm';
import type { IceServer, PeerInfo, ServerMessage } from '../../../../server/signaling/src/messages.ts';
import { randomHex } from './crypto.ts';
import { loadProfile, saveProfile } from './device.ts';
import { countFiles, download, type Picked } from './files.ts';
import { PeerLink, type LinkSignal, type Transport } from './link.ts';
import { ACK_BYTES, CHUNK_BYTES, MAX_FILES, validateOffer, type Control, type FileMeta, type Frame } from './protocol.ts';
import { Signaling, type Profile } from './signaling.ts';
import { BlobSink, FolderSink, type Sink } from './sink.ts';

const CONNECT_TIMEOUT_MS = 25_000;
const DECISION_TIMEOUT_MS = 5 * 60_000;
const READ_BYTES = 16 * CHUNK_BYTES;
const MAX_PENDING_OFFERS = 3;

export type TransferState = 'connecting' | 'waiting' | 'active' | 'done' | 'rejected' | 'cancelled' | 'failed';

export interface TransferFile extends FileMeta {
  done: boolean;
  blob?: Blob;
}

export interface Transfer {
  key: number;
  peer: PeerInfo;
  direction: 'send' | 'receive';
  files: TransferFile[];
  total: number;
  bytes: number;
  /** Bytes por segundo. */
  speed: number;
  state: TransferState;
  transport: Transport | null;
  /** Palavras que têm de ser iguais nos dois ecrãs. */
  words: string[];
  error: string | null;
  toFolder: boolean;
}

export interface Snapshot {
  online: boolean;
  profile: Profile;
  peers: PeerInfo[];
  transfers: Transfer[];
  code: { value: string; expires: number } | null;
  shareOrigin: string | null;
  notice: { id: number; text: string; tone: 'info' | 'error' } | null;
}

interface Outgoing {
  t: Transfer;
  source: Picked[];
  id: number;
  link: PeerLink | null;
  decide: ((accepted: boolean) => void) | null;
  allSaved: (() => void) | null;
  mark: { at: number; bytes: number };
}

interface Incoming {
  t: Transfer;
  id: number;
  link: PeerLink;
  sink: Sink | null;
  hasher: Awaited<ReturnType<typeof createBLAKE3>> | null;
  current: number;
  got: number;
  unacked: number;
  chain: Promise<void>;
  mark: { at: number; bytes: number };
}

const LINK_LOST = 'A ligação caiu. Confirme que os dois dispositivos têm a página aberta e tente de novo.';

const isOver = (s: TransferState) => s === 'done' || s === 'rejected' || s === 'cancelled' || s === 'failed';

export class DropClient {
  private snap: Snapshot;
  private readonly listeners = new Set<() => void>();
  private notifyTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly signaling: Signaling;
  private selfId = '';
  private iceServers: IceServer[] = [];
  private relayMaxBytes = 0;
  private readonly forceRelay = new URLSearchParams(location.search).get('transport') === 'relay';
  private readonly links = new Map<string, PeerLink>();
  private readonly waiters = new Map<string, { ok: (l: PeerLink) => void; fail: (e: Error) => void }[]>();
  private readonly outgoing = new Map<number, Outgoing>();
  private readonly incoming = new Map<number, Incoming>();
  private nextKey = 1;
  private noticeId = 0;
  private wantCode = false;
  private codeTimer: ReturnType<typeof setTimeout> | undefined;
  private wakeLock: WakeLockSentinel | null = null;

  constructor() {
    this.snap = { online: false, profile: loadProfile(), peers: [], transfers: [], code: null, shareOrigin: null, notice: null };
    this.signaling = new Signaling(() => this.snap.profile, {
      message: (m) => this.onServer(m),
      relay: (from, data) => this.links.get(from)?.receiveRelay(data),
      status: (online) => this.onStatus(online),
    });
    window.addEventListener('beforeunload', (e) => {
      if (this.busy()) e.preventDefault();
    });
    window.addEventListener('pagehide', () => {
      for (const link of [...this.links.values()]) link.close();
    });
    document.addEventListener('visibilitychange', () => void this.keepAwake());
  }

  // ---- estado observável ----

  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };
  getSnapshot = (): Snapshot => this.snap;

  private patch(change: Partial<Snapshot>): void {
    this.snap = { ...this.snap, ...change };
    for (const fn of this.listeners) fn();
  }

  private publishTransfers(): void {
    clearTimeout(this.notifyTimer);
    this.notifyTimer = undefined;
    this.patch({ transfers: this.snap.transfers.map((t) => ({ ...this.live(t.key, t) })) });
  }

  /** A versão mutável vive em incoming/outgoing; o React recebe sempre cópias. */
  private live(key: number, fallback: Transfer): Transfer {
    return this.incoming.get(key)?.t ?? this.outgoing.get(key)?.t ?? fallback;
  }

  private progress(x: { t: Transfer; mark: { at: number; bytes: number } }): void {
    const now = performance.now();
    const elapsed = now - x.mark.at;
    if (elapsed >= 500) {
      const rate = ((x.t.bytes - x.mark.bytes) / elapsed) * 1000;
      x.t.speed = x.t.speed === 0 ? rate : x.t.speed * 0.6 + rate * 0.4;
      x.mark = { at: now, bytes: x.t.bytes };
    }
    this.notifyTimer ??= setTimeout(() => this.publishTransfers(), 100);
  }

  private setState(t: Transfer, state: TransferState, error: string | null = null): void {
    if (isOver(t.state)) return;
    t.state = state;
    t.error = error;
    this.publishTransfers();
    void this.keepAwake();
  }

  notify(text: string, tone: 'info' | 'error' = 'info'): void {
    const id = ++this.noticeId;
    this.patch({ notice: { id, text, tone } });
    setTimeout(() => {
      if (this.snap.notice?.id === id) this.patch({ notice: null });
    }, 6000);
  }

  private busy(): boolean {
    return this.snap.transfers.some((t) => this.live(t.key, t).state === 'active');
  }

  /** Impede o ecrã do telemóvel de se apagar a meio de uma transferência. */
  private async keepAwake(): Promise<void> {
    if (!('wakeLock' in navigator)) return;
    if (this.busy() && document.visibilityState === 'visible') {
      if (!this.wakeLock || this.wakeLock.released) this.wakeLock = await navigator.wakeLock.request('screen').catch(() => null);
    } else {
      await this.wakeLock?.release().catch(() => undefined);
      this.wakeLock = null;
    }
  }

  // ---- perfil e emparelhamento ----

  updateProfile(change: Partial<Pick<Profile, 'name' | 'visible'>>): void {
    const profile = { ...this.snap.profile, ...change };
    saveProfile(profile);
    this.patch({ profile });
    this.signaling.send({ t: 'update', name: profile.name, visible: profile.visible });
  }

  showCode(): void {
    this.wantCode = true;
    if (!this.snap.code) this.signaling.send({ t: 'code-create' });
  }

  hideCode(): void {
    this.wantCode = false;
    clearTimeout(this.codeTimer);
    this.patch({ code: null });
  }

  joinCode(code: string): void {
    this.signaling.send({ t: 'code-join', code });
  }

  private onStatus(online: boolean): void {
    if (!online) {
      for (const link of [...this.links.values()]) if (link.transport !== 'direct') link.close(false);
      clearTimeout(this.codeTimer);
      this.patch({ online, code: null });
      return;
    }
    this.patch({ online });
    if (this.wantCode) this.showCode();
  }

  private onServer(m: ServerMessage): void {
    switch (m.t) {
      case 'welcome':
        this.selfId = m.id;
        this.iceServers = m.iceServers;
        this.relayMaxBytes = m.relayMaxBytes;
        this.patch({ shareOrigin: m.shareOrigin });
        // Mudanças feitas enquanto a ligação abria.
        this.signaling.send({ t: 'update', name: this.snap.profile.name, visible: this.snap.profile.visible });
        break;
      case 'peers': {
        const epochs = new Map(m.peers.map((p) => [p.id, p.epoch]));
        for (const old of this.snap.peers) {
          const link = this.links.get(old.id);
          // Pelo servidor intermédio, sair ou voltar a ligar-se perde blocos: a ligação acabou.
          if (link?.transport === 'relay' && epochs.get(old.id) !== old.epoch) link.close();
        }
        this.patch({ peers: m.peers });
        break;
      }
      case 'code':
        clearTimeout(this.codeTimer);
        if (!this.wantCode) return;
        this.patch({ code: { value: m.code, expires: Date.now() + m.ttlMs } });
        this.codeTimer = setTimeout(() => this.signaling.send({ t: 'code-create' }), Math.max(5000, m.ttlMs - 10_000));
        break;
      case 'paired':
        this.notify(`Ligado a ${m.peer.name}`);
        if (this.wantCode) this.signaling.send({ t: 'code-create' });
        break;
      case 'signal':
        this.onSignal(m.from, m.data as LinkSignal);
        break;
      case 'error':
        this.onServerError(m);
    }
  }

  private onServerError(m: Extract<ServerMessage, { t: 'error' }>): void {
    if (m.error === 'code-invalid') this.notify('Esse código não existe ou já expirou. Peça um novo no outro dispositivo.', 'error');
    else if (m.error === 'code-own') this.notify('Esse é o código deste dispositivo. Escreva-o no outro.', 'error');
    else if (m.error === 'rate-limited') this.notify('Demasiadas tentativas. Espere um minuto e tente de novo.', 'error');
    else if (m.error === 'relay-limit' && m.peer) this.dropLink(m.peer, 'O limite de dados do servidor foi atingido.');
    else if (m.error === 'peer-unavailable' && m.peer) {
      const link = this.links.get(m.peer);
      if (link?.state === 'connecting') link.close(false);
      this.failWaiters(m.peer);
    }
  }

  // ---- ligações ----

  private onSignal(from: string, s: LinkSignal): void {
    if (!s || typeof s !== 'object') return;
    const link = this.links.get(from);
    if (s.k === 'knock') {
      if (this.selfId < from && link?.state !== 'connecting') this.startLink(from);
      return;
    }
    if (s.k === 'start') {
      if (this.selfId > from && /^[0-9a-f]{32}$/.test(s.sid)) this.createLink(from, s.sid, s.commit);
      return;
    }
    if (link && link.sid === s.sid) link.handle(s);
  }

  private startLink(peerId: string): void {
    this.createLink(peerId, randomHex(16));
  }

  private createLink(peerId: string, sid: string, peerCommit?: string): void {
    this.dropLink(peerId, LINK_LOST, false);
    const link = new PeerLink({
      sid,
      peerCommit,
      iceServers: this.iceServers,
      relayAllowed: this.relayMaxBytes > 0,
      forceRelay: this.forceRelay,
      signal: (data) => this.signaling.send({ t: 'signal', to: peerId, data }),
      relay: (data) => this.signaling.relay(peerId, data),
      onReady: () => {
        for (const w of this.takeWaiters(peerId)) w.ok(link);
      },
      onFrame: (f) => this.onFrame(peerId, link, f),
      onClose: () => {
        if (this.links.get(peerId) !== link) return;
        this.links.delete(peerId);
        this.failWaiters(peerId);
        this.failTransfers(link, LINK_LOST);
      },
    });
    this.links.set(peerId, link);
  }

  private dropLink(peerId: string, reason: string, tellPeer = true): void {
    const link = this.links.get(peerId);
    if (!link) return;
    this.links.delete(peerId);
    link.close(tellPeer);
    this.failTransfers(link, reason);
  }

  private failTransfers(link: PeerLink, reason: string): void {
    for (const o of this.outgoing.values()) {
      if (o.link !== link) continue;
      this.setState(o.t, 'failed', reason);
      this.settle(o);
    }
    for (const x of this.incoming.values()) if (x.link === link) this.endIncoming(x, 'failed', reason);
  }

  private takeWaiters(peerId: string) {
    const list = this.waiters.get(peerId) ?? [];
    this.waiters.delete(peerId);
    return list;
  }

  private failWaiters(peerId: string): void {
    for (const w of this.takeWaiters(peerId)) w.fail(new Error('Não foi possível ligar. Confirme que a página está aberta no outro dispositivo.'));
  }

  private connect(peerId: string): Promise<PeerLink> {
    const existing = this.links.get(peerId);
    if (existing?.state === 'ready') return Promise.resolve(existing);
    return new Promise((ok, fail) => {
      const list = this.waiters.get(peerId) ?? [];
      list.push({ ok, fail });
      this.waiters.set(peerId, list);
      setTimeout(() => {
        if (this.waiters.get(peerId) === list) this.failWaiters(peerId);
      }, CONNECT_TIMEOUT_MS);
      if (existing) return;
      // Só o identificador menor inicia, para os dois nunca se cruzarem.
      if (this.selfId < peerId) this.startLink(peerId);
      else this.signaling.send({ t: 'signal', to: peerId, data: { k: 'knock' } satisfies LinkSignal });
    });
  }

  // ---- envio ----

  send(peer: PeerInfo, source: Picked[]): void {
    if (source.length === 0) return;
    if (source.length > MAX_FILES) return this.notify(`Envie no máximo ${MAX_FILES} ficheiros de cada vez.`, 'error');
    const files = source.map(({ file, path }) => ({ path, size: file.size, type: file.type, done: false }));
    const t = this.newTransfer(peer, 'send', files, 'connecting');
    const o: Outgoing = { t, source, id: 0, link: null, decide: null, allSaved: null, mark: { at: performance.now(), bytes: 0 } };
    this.outgoing.set(t.key, o);
    this.add(t);
    this.runSend(o).catch((e: unknown) => {
      this.setState(t, 'failed', e instanceof Error ? e.message : LINK_LOST);
    });
  }

  /** Volta a enviar só os ficheiros que o outro lado ainda não guardou. */
  retry(key: number): void {
    const o = this.outgoing.get(key);
    if (!o) return;
    const missing = o.source.filter((_, i) => !o.t.files[i]!.done);
    const peer = this.snap.peers.find((p) => p.id === o.t.peer.id);
    if (!peer) return this.notify(`${o.t.peer.name} já não está disponível. Volte a ligá-lo.`, 'error');
    this.dismiss(key);
    this.send(peer, missing);
  }

  private async runSend(o: Outgoing): Promise<void> {
    const { t } = o;
    const over = () => isOver(t.state);
    const link = await this.connect(t.peer.id);
    if (over()) return;
    if (link.transport === 'relay' && t.total * 1.01 > this.relayMaxBytes) {
      throw new Error('Não foi possível ligar directamente, e o envio excede o limite do servidor. Ponha os dois dispositivos na mesma rede Wi-Fi.');
    }
    o.link = link;
    o.id = link.nextId++;
    t.transport = link.transport;
    t.words = link.words;
    this.setState(t, 'waiting');

    const decision = new Promise<boolean>((resolve) => (o.decide = resolve));
    const timeout = setTimeout(() => {
      link.sendControl({ t: 'cancel', id: o.id, by: 'sender', reason: 'user' });
      this.setState(t, 'failed', `${t.peer.name} não respondeu.`);
      o.decide?.(false);
    }, DECISION_TIMEOUT_MS);
    link.sendControl({ t: 'offer', id: o.id, files: t.files.map(({ path, size, type }) => ({ path, size, type })) });
    const accepted = await decision;
    clearTimeout(timeout);
    if (!accepted || over()) return;

    const saved = new Promise<void>((resolve) => (o.allSaved = resolve));
    o.mark = { at: performance.now(), bytes: 0 };
    this.setState(t, 'active');
    const hasher = await createBLAKE3();
    for (let i = 0; i < o.source.length; i++) {
      const { file } = o.source[i]!;
      if (over()) return;
      link.sendControl({ t: 'file', id: o.id, i });
      hasher.init();
      for (let at = 0; at < file.size; at += READ_BYTES) {
        let block: Uint8Array;
        try {
          block = new Uint8Array(await file.slice(at, at + READ_BYTES).arrayBuffer());
        } catch {
          link.sendControl({ t: 'cancel', id: o.id, by: 'sender', reason: 'read' });
          throw new Error(`Não foi possível ler "${file.name}". Foi movido ou alterado?`);
        }
        for (let p = 0; p < block.length; p += CHUNK_BYTES) {
          const part = block.subarray(p, p + CHUNK_BYTES);
          hasher.update(part);
          await link.sendChunk(o.id, part);
          if (over()) return;
        }
      }
      link.sendControl({ t: 'file-end', id: o.id, i, hash: hasher.digest('hex') });
    }
    await saved;
    this.setState(t, 'done');
  }

  /** Liberta quem estiver à espera depois de a transferência terminar por outra via. */
  private settle(o: Outgoing): void {
    o.decide?.(false);
    o.allSaved?.();
  }

  // ---- recepção ----

  accept(key: number, folder?: FileSystemDirectoryHandle): void {
    const x = this.incoming.get(key);
    if (!x || x.t.state !== 'waiting') return;
    x.sink = folder ? new FolderSink(folder) : new BlobSink();
    x.t.toFolder = Boolean(folder);
    x.mark = { at: performance.now(), bytes: 0 };
    this.setState(x.t, 'active');
    x.link.sendControl({ t: 'accept', id: x.id });
  }

  reject(key: number): void {
    const x = this.incoming.get(key);
    if (!x || x.t.state !== 'waiting') return;
    x.link.sendControl({ t: 'reject', id: x.id });
    this.incoming.delete(key);
    this.patch({ transfers: this.snap.transfers.filter((t) => t.key !== key) });
  }

  cancel(key: number): void {
    const o = this.outgoing.get(key);
    if (o) {
      if (o.id) o.link?.sendControl({ t: 'cancel', id: o.id, by: 'sender', reason: 'user' });
      this.setState(o.t, 'cancelled');
      this.settle(o);
    }
    const x = this.incoming.get(key);
    if (x) {
      x.link.sendControl({ t: 'cancel', id: x.id, by: 'receiver', reason: 'user' });
      this.endIncoming(x, 'cancelled');
    }
  }

  dismiss(key: number): void {
    this.incoming.delete(key);
    this.outgoing.delete(key);
    this.patch({ transfers: this.snap.transfers.filter((t) => t.key !== key) });
  }

  private onFrame(peerId: string, link: PeerLink, frame: Frame): void {
    if (frame.kind === 'chunk') {
      const x = this.findIncoming(link, frame.id);
      // Blocos ainda a caminho de uma transferência cancelada: confirmar para libertar a janela do outro lado.
      if (!x || x.t.state !== 'active') return link.sendControl({ t: 'ack', id: frame.id, n: frame.data.length });
      const discard = () => link.sendControl({ t: 'ack', id: frame.id, n: frame.data.length });
      this.enqueue(x, () => this.writeChunk(x, frame.data), discard);
      return;
    }
    const m: Control = frame.msg;
    switch (m.t) {
      case 'offer':
        this.onOffer(peerId, link, m);
        break;
      case 'accept':
        this.findOutgoing(link, m.id)?.decide?.(true);
        break;
      case 'reject': {
        const o = this.findOutgoing(link, m.id);
        if (!o || o.t.state !== 'waiting') break;
        this.setState(o.t, 'rejected');
        this.settle(o);
        break;
      }
      case 'ack': {
        link.acked(m.n);
        const o = this.findOutgoing(link, m.id);
        if (!o || o.t.state !== 'active') break;
        o.t.bytes = Math.min(o.t.total, o.t.bytes + Math.max(0, Number(m.n) || 0));
        this.progress(o);
        break;
      }
      case 'saved': {
        const o = this.findOutgoing(link, m.id);
        const file = o?.t.files[m.i];
        if (!o || !file) break;
        file.done = true;
        if (o.t.files.every((f) => f.done)) o.allSaved?.();
        break;
      }
      case 'file': {
        const x = this.findIncoming(link, m.id);
        if (x?.t.state === 'active') this.enqueue(x, () => this.beginFile(x, m.i));
        break;
      }
      case 'file-end': {
        const x = this.findIncoming(link, m.id);
        if (x?.t.state === 'active') this.enqueue(x, () => this.endFile(x, m.i, m.hash));
        break;
      }
      case 'cancel': {
        if (m.by === 'sender') {
          const x = this.findIncoming(link, m.id);
          if (!x) break;
          if (x.t.state === 'waiting') this.notify(`${x.t.peer.name} cancelou o envio.`);
          this.endIncoming(x, m.reason === 'read' ? 'failed' : 'cancelled', m.reason === 'read' ? 'Um ficheiro deixou de estar disponível no outro dispositivo.' : null);
          break;
        }
        const o = this.findOutgoing(link, m.id);
        if (!o) break;
        if (m.reason === 'write') this.setState(o.t, 'failed', 'O outro dispositivo não conseguiu guardar os ficheiros. Pode não ter espaço.');
        else if (m.reason === 'corrupt') this.setState(o.t, 'failed', 'Um ficheiro chegou alterado e foi descartado.');
        else this.setState(o.t, 'cancelled');
        this.settle(o);
      }
    }
  }

  private findIncoming(link: PeerLink, id: number): Incoming | undefined {
    for (const x of this.incoming.values()) if (x.link === link && x.id === id) return x;
  }
  private findOutgoing(link: PeerLink, id: number): Outgoing | undefined {
    for (const o of this.outgoing.values()) if (o.link === link && o.id === id) return o;
  }

  private onOffer(peerId: string, link: PeerLink, m: Extract<Control, { t: 'offer' }>): void {
    const files = validateOffer(m.files);
    const pending = [...this.incoming.values()].filter((x) => x.link === link && x.t.state === 'waiting').length;
    const peer = this.snap.peers.find((p) => p.id === peerId);
    if (!files || !peer || !Number.isSafeInteger(m.id) || pending >= MAX_PENDING_OFFERS || this.findIncoming(link, m.id)) {
      return link.sendControl({ t: 'reject', id: m.id });
    }
    const t = this.newTransfer(peer, 'receive', files.map((f) => ({ ...f, done: false })), 'waiting');
    t.transport = link.transport;
    t.words = link.words;
    this.incoming.set(t.key, {
      t, id: m.id, link, sink: null, hasher: null, current: -1, got: 0, unacked: 0,
      chain: Promise.resolve(), mark: { at: performance.now(), bytes: 0 },
    });
    this.add(t);
    if (document.visibilityState === 'hidden') document.title = `${countFiles(files.length)} de ${peer.name}`;
  }

  /** As escritas são assíncronas, mas têm de acontecer pela ordem de chegada. */
  private enqueue(x: Incoming, work: () => Promise<void>, discard?: () => void): void {
    x.chain = x.chain.then(async () => {
      if (x.t.state !== 'active') return discard?.();
      try {
        await work();
      } catch (e) {
        console.warn('Falha ao receber:', e);
        const corrupt = e instanceof CorruptError;
        x.link.sendControl({ t: 'cancel', id: x.id, by: 'receiver', reason: corrupt ? 'corrupt' : 'write' });
        this.endIncoming(x, 'failed', corrupt ? 'Um ficheiro chegou alterado e foi descartado.' : 'Não foi possível guardar. Confirme se há espaço livre.');
      }
    });
  }

  private async beginFile(x: Incoming, i: number): Promise<void> {
    if (i !== x.t.files.findIndex((f) => !f.done) || x.current !== -1) throw new CorruptError();
    x.hasher ??= await createBLAKE3();
    x.hasher.init();
    x.current = i;
    x.got = 0;
    await x.sink!.begin(x.t.files[i]!.path, x.t.files[i]!.type);
  }

  private async writeChunk(x: Incoming, data: Uint8Array): Promise<void> {
    const file = x.t.files[x.current];
    if (!file || x.got + data.length > file.size) throw new CorruptError();
    x.hasher!.update(data);
    await x.sink!.write(data);
    x.got += data.length;
    x.t.bytes += data.length;
    x.unacked += data.length;
    if (x.unacked >= ACK_BYTES) this.flushAck(x);
    this.progress(x);
  }

  private flushAck(x: Incoming): void {
    if (x.unacked > 0) x.link.sendControl({ t: 'ack', id: x.id, n: x.unacked });
    x.unacked = 0;
  }

  private async endFile(x: Incoming, i: number, hash: string): Promise<void> {
    const file = x.t.files[i];
    if (!file || i !== x.current || x.got !== file.size || x.hasher!.digest('hex') !== hash) throw new CorruptError();
    this.flushAck(x);
    const blob = await x.sink!.finish();
    if (isOver(x.t.state)) return;
    x.current = -1;
    file.done = true;
    if (blob) file.blob = blob;
    x.link.sendControl({ t: 'saved', id: x.id, i });
    if (!x.t.files.every((f) => f.done)) return;
    this.setState(x.t, 'done');
    if (blob && x.t.files.length === 1) download(blob, file.path.split('/').pop()!);
  }

  private endIncoming(x: Incoming, state: TransferState, error: string | null = null): void {
    if (isOver(x.t.state)) return;
    if (x.t.state === 'waiting') {
      // Um pedido que nunca foi aceite não deixa rasto na lista.
      this.dismiss(x.t.key);
      return;
    }
    this.setState(x.t, state, error);
    this.flushAck(x);
    x.chain = x.chain.then(() => x.sink?.abort()).catch(() => undefined);
  }

  private newTransfer(peer: PeerInfo, direction: Transfer['direction'], files: TransferFile[], state: TransferState): Transfer {
    return {
      key: this.nextKey++, peer, direction, files, state,
      total: files.reduce((n, f) => n + f.size, 0),
      bytes: 0, speed: 0, transport: null, words: [], error: null, toFolder: false,
    };
  }

  private add(t: Transfer): void {
    this.patch({ transfers: [{ ...t }, ...this.snap.transfers] });
  }
}

class CorruptError extends Error {}
