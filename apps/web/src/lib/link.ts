import type { IceServer } from '../../../../server/signaling/src/messages.ts';
import { commitment, deriveKeys, newKeyPair, SecureChannel } from './crypto.ts';
import { ACK_BYTES, encodeChunk, encodeControl, FrameDecoder, WINDOW_BYTES, type Control, type Frame } from './protocol.ts';

const DIRECT_TIMEOUT_MS = 8_000;

export type Transport = 'direct' | 'relay';

export type LinkSignal =
  | { k: 'knock' }
  | { k: 'start'; sid: string; commit: string }
  | { k: 'key'; sid: string; pub: string }
  | { k: 'reveal'; sid: string; pub: string }
  | { k: 'sdp'; sid: string; desc: RTCSessionDescriptionInit }
  | { k: 'ice'; sid: string; cand: RTCIceCandidateInit }
  | { k: 'relay'; sid: string }
  | { k: 'bye'; sid: string };

export interface LinkOptions {
  sid: string;
  /** Compromisso recebido em `start`; ausente em quem inicia. */
  peerCommit?: string;
  iceServers: IceServer[];
  relayAllowed: boolean;
  forceRelay: boolean;
  signal(data: LinkSignal): void;
  relay(data: Uint8Array): boolean;
  onReady(): void;
  onFrame(frame: Frame): void;
  onClose(): void;
}

/**
 * Ligação segura a um dispositivo. Troca de chaves pela sinalização, depois WebRTC; se a ligação
 * directa não abrir a tempo, quem iniciou manda os dois mudarem para o servidor intermédio.
 */
export class PeerLink {
  readonly sid: string;
  state: 'connecting' | 'ready' | 'closed' = 'connecting';
  transport: Transport | null = null;
  words: string[] = [];
  nextId = 1;

  private readonly opt: LinkOptions;
  private readonly initiator: boolean;
  private readonly keys = newKeyPair();
  private peerPub = '';
  private secure: SecureChannel | null = null;
  private readonly decoder = new FrameDecoder();
  private pc: RTCPeerConnection | null = null;
  private dc: RTCDataChannel | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private chain: Promise<void> = Promise.resolve();
  private inFlight = 0;
  private waiting: (() => void)[] = [];

  constructor(opt: LinkOptions) {
    this.opt = opt;
    this.sid = opt.sid;
    this.initiator = opt.peerCommit === undefined;
    if (this.initiator) this.opt.signal({ k: 'start', sid: this.sid, commit: commitment(this.keys.publicHex) });
    else this.opt.signal({ k: 'key', sid: this.sid, pub: this.keys.publicHex });
  }

  handle(s: LinkSignal): void {
    this.chain = this.chain.then(() => (this.state === 'closed' ? undefined : this.process(s))).catch((e: unknown) => {
      console.warn('Ligação interrompida:', e);
      this.close();
    });
  }

  private async process(s: LinkSignal): Promise<void> {
    switch (s.k) {
      case 'key':
        if (!this.initiator || this.secure) return;
        this.agree(s.pub);
        this.opt.signal({ k: 'reveal', sid: this.sid, pub: this.keys.publicHex });
        if (this.opt.forceRelay || typeof RTCPeerConnection === 'undefined') return this.fallback();
        await this.offer();
        return;
      case 'reveal':
        if (this.initiator || this.secure) return;
        if (commitment(s.pub) !== this.opt.peerCommit) throw new Error('a chave não corresponde ao compromisso');
        this.agree(s.pub);
        return;
      case 'sdp': {
        if (!this.secure || this.transport === 'relay') return;
        const pc = this.connection();
        await pc.setRemoteDescription(s.desc);
        if (s.desc.type === 'offer') {
          await pc.setLocalDescription();
          this.opt.signal({ k: 'sdp', sid: this.sid, desc: pc.localDescription!.toJSON() as RTCSessionDescriptionInit });
        }
        return;
      }
      case 'ice':
        await this.pc?.addIceCandidate(s.cand).catch(() => undefined); // um candidato inválido não impede os outros
        return;
      case 'relay':
        if (!this.initiator && this.secure && this.opt.relayAllowed) this.useRelay();
        return;
      case 'bye':
        this.close(false);
    }
  }

  private agree(pub: string): void {
    this.peerPub = pub;
    const keys = deriveKeys(this.keys, this.peerPub, this.initiator, this.sid);
    this.secure = new SecureChannel(keys);
    this.words = keys.words;
  }

  private connection(): RTCPeerConnection {
    if (this.pc) return this.pc;
    const pc = new RTCPeerConnection({ iceServers: this.opt.iceServers });
    this.pc = pc;
    pc.onicecandidate = (e) => {
      if (e.candidate) this.opt.signal({ k: 'ice', sid: this.sid, cand: e.candidate.toJSON() });
    };
    pc.ondatachannel = (e) => this.bind(e.channel);
    pc.onconnectionstatechange = () => {
      if (pc !== this.pc || pc.connectionState !== 'failed') return;
      if (this.state === 'connecting') {
        if (this.initiator) this.fallback();
      } else this.close();
    };
    return pc;
  }

  private async offer(): Promise<void> {
    const pc = this.connection();
    this.bind(pc.createDataChannel('nexora', { ordered: true }));
    this.timer = setTimeout(() => this.fallback(), DIRECT_TIMEOUT_MS);
    await pc.setLocalDescription();
    this.opt.signal({ k: 'sdp', sid: this.sid, desc: pc.localDescription!.toJSON() as RTCSessionDescriptionInit });
  }

  private bind(dc: RTCDataChannel): void {
    this.dc = dc;
    dc.binaryType = 'arraybuffer';
    dc.onopen = () => {
      if (this.state === 'connecting' && this.dc === dc) this.ready('direct');
    };
    dc.onmessage = (e: MessageEvent<ArrayBuffer>) => {
      if (this.dc === dc) this.receive(new Uint8Array(e.data));
    };
    dc.onclose = () => {
      if (this.dc === dc && this.transport === 'direct') this.close();
    };
  }

  private fallback(): void {
    if (this.state !== 'connecting') return;
    if (!this.opt.relayAllowed) return this.close();
    this.opt.signal({ k: 'relay', sid: this.sid });
    this.useRelay();
  }

  private useRelay(): void {
    const pc = this.pc;
    this.pc = null;
    this.dc = null;
    pc?.close();
    this.ready('relay');
  }

  private ready(transport: Transport): void {
    clearTimeout(this.timer);
    this.transport = transport;
    this.state = 'ready';
    this.opt.onReady();
  }

  /** Passa pela fila dos sinais: os primeiros blocos podem chegar antes de o pedido `relay` ser tratado. */
  receiveRelay(data: Uint8Array): void {
    this.chain = this.chain.then(() => {
      if (this.transport === 'relay') this.receive(data);
    });
  }

  private receive(data: Uint8Array): void {
    if (this.state === 'closed' || !this.secure) return;
    try {
      const frame = this.decoder.push(this.secure.open(data));
      if (frame) this.opt.onFrame(frame);
    } catch (e) {
      console.warn('Bloco inválido:', e);
      this.close();
    }
  }

  private transmit(plain: Uint8Array): void {
    if (this.state !== 'ready' || !this.secure) throw new Error('ligação fechada');
    const sealed = this.secure.seal(plain);
    let sent = true;
    if (this.transport === 'relay') sent = this.opt.relay(sealed);
    else {
      try {
        this.dc!.send(sealed as Uint8Array<ArrayBuffer>);
      } catch {
        sent = false;
      }
    }
    if (sent) return;
    this.close();
    throw new Error('ligação fechada');
  }

  sendControl(msg: Control): void {
    if (this.state !== 'ready') return;
    try {
      for (const frame of encodeControl(msg)) this.transmit(frame);
    } catch {
      this.close();
    }
  }

  /** Espera por espaço na janela antes de cifrar e enviar. */
  async sendChunk(id: number, data: Uint8Array): Promise<void> {
    while (this.state === 'ready' && this.inFlight + data.length > WINDOW_BYTES) {
      await new Promise<void>((resolve) => this.waiting.push(resolve));
    }
    this.inFlight += data.length;
    this.transmit(encodeChunk(id, data));
  }

  acked(n: number): void {
    if (!Number.isSafeInteger(n) || n <= 0) return;
    this.inFlight = Math.max(0, this.inFlight - n);
    if (this.inFlight + ACK_BYTES <= WINDOW_BYTES) for (const wake of this.waiting.splice(0)) wake();
  }

  close(tellPeer = true): void {
    if (this.state === 'closed') return;
    this.state = 'closed';
    clearTimeout(this.timer);
    if (tellPeer) this.opt.signal({ k: 'bye', sid: this.sid });
    this.dc?.close();
    this.pc?.close();
    for (const wake of this.waiting.splice(0)) wake();
    this.opt.onClose();
  }
}
