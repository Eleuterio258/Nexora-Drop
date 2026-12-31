import { CLOSE_REPLACED, RELAY_ID_BYTES, type ClientMessage, type DeviceKind, type ServerMessage } from '../../../../server/signaling/src/messages.ts';
import { randomHex } from './crypto.ts';

const TOKEN_KEY = 'nexora.token';

function loadToken(): string {
  try {
    const saved = sessionStorage.getItem(TOKEN_KEY);
    if (saved && /^[0-9a-f]{64}$/.test(saved)) return saved;
  } catch { /* armazenamento bloqueado */ }
  return newToken();
}

function newToken(): string {
  const token = randomHex(32);
  try {
    sessionStorage.setItem(TOKEN_KEY, token);
  } catch { /* fica só em memória */ }
  return token;
}

export interface Profile {
  name: string;
  kind: DeviceKind;
  os: string;
  visible: boolean;
}

interface Handlers {
  message(msg: ServerMessage): void;
  relay(from: string, data: Uint8Array): void;
  status(online: boolean): void;
}

export class Signaling {
  private ws: WebSocket | null = null;
  private token = loadToken();
  private attempt = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private queue: ClientMessage[] = [];
  private online = false;
  private readonly profile: () => Profile;
  private readonly on: Handlers;

  constructor(profile: () => Profile, on: Handlers) {
    this.profile = profile;
    this.on = on;
    this.open();
    const wake = () => {
      if (document.visibilityState === 'visible') this.reconnectNow();
    };
    document.addEventListener('visibilitychange', wake);
    window.addEventListener('online', wake);
  }

  private reconnectNow(): void {
    if (this.ws && this.ws.readyState <= WebSocket.OPEN) return;
    clearTimeout(this.timer);
    this.open();
  }

  private open(): void {
    const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    ws.onopen = () => {
      const hello: ClientMessage = { t: 'hello', token: this.token, ...this.profile() };
      ws.send(JSON.stringify(hello));
    };
    ws.onmessage = (e: MessageEvent<string | ArrayBuffer>) => {
      if (typeof e.data !== 'string') {
        const bytes = new Uint8Array(e.data);
        const from = Array.from(bytes.subarray(0, RELAY_ID_BYTES), (b) => b.toString(16).padStart(2, '0')).join('');
        this.on.relay(from, bytes.subarray(RELAY_ID_BYTES));
        return;
      }
      const msg = JSON.parse(e.data) as ServerMessage;
      this.on.message(msg);
      if (msg.t === 'welcome') {
        this.attempt = 0;
        this.online = true;
        this.on.status(true);
        for (const m of this.queue.splice(0)) this.send(m);
      }
    };
    ws.onclose = (e) => {
      if (this.ws !== ws) return;
      // Separador duplicado: este passa a ser um dispositivo próprio.
      if (e.code === CLOSE_REPLACED) this.token = newToken();
      this.online = false;
      this.on.status(false);
      const delay = Math.min(10_000, 400 * 2 ** this.attempt++) * (0.7 + Math.random() * 0.6);
      this.timer = setTimeout(() => this.open(), delay);
    };
  }

  /**
   * Só o código escrito pela pessoa espera pela ligação. Os sinais perdem a validade, e o código
   * próprio é pedido quando a ligação abre: pedi-lo duas vezes anularia o que já está no ecrã.
   */
  send(msg: ClientMessage): void {
    if (this.online && this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(msg));
    else if (msg.t === 'code-join') this.queue.push(msg);
  }

  relay(to: string, data: Uint8Array): boolean {
    if (!this.online || this.ws?.readyState !== WebSocket.OPEN) return false;
    const frame = new Uint8Array(RELAY_ID_BYTES + data.length);
    for (let i = 0; i < RELAY_ID_BYTES; i++) frame[i] = parseInt(to.slice(i * 2, i * 2 + 2), 16);
    frame.set(data, RELAY_ID_BYTES);
    this.ws.send(frame);
    return true;
  }
}
