/** Protocolo entre os dois navegadores, transportado dentro de SecureChannel. */
export const CHUNK_BYTES = 64 * 1024 - 64; // cabe, já cifrado, no limite de 64 KiB dos data channels
export const WINDOW_BYTES = 8 * 1024 * 1024; // máximo enviado e ainda não confirmado
export const ACK_BYTES = 256 * 1024;
export const MAX_FILES = 5000;
const CONTROL_PART = 60 * 1024;
const MAX_CONTROL = 4 * 1024 * 1024;

export interface FileMeta {
  /** Nome, com subpastas separadas por "/". */
  path: string;
  size: number;
  type: string;
}

export type Control =
  | { t: 'offer'; id: number; files: FileMeta[] }
  | { t: 'accept'; id: number }
  | { t: 'reject'; id: number }
  | { t: 'file'; id: number; i: number }
  | { t: 'file-end'; id: number; i: number; hash: string }
  | { t: 'saved'; id: number; i: number }
  | { t: 'ack'; id: number; n: number }
  /** `by`: quem cancela, do ponto de vista de quem envia esta mensagem. */
  | { t: 'cancel'; id: number; by: 'sender' | 'receiver'; reason?: 'user' | 'corrupt' | 'write' | 'read' };

const FRAME = { controlPart: 0, controlEnd: 1, chunk: 2 } as const;
const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function encodeControl(msg: Control): Uint8Array[] {
  const body = encoder.encode(JSON.stringify(msg));
  const frames: Uint8Array[] = [];
  for (let at = 0; at < body.length; at += CONTROL_PART) {
    const part = body.subarray(at, at + CONTROL_PART);
    const frame = new Uint8Array(part.length + 1);
    frame[0] = at + CONTROL_PART >= body.length ? FRAME.controlEnd : FRAME.controlPart;
    frame.set(part, 1);
    frames.push(frame);
  }
  return frames;
}

export function encodeChunk(id: number, data: Uint8Array): Uint8Array {
  const frame = new Uint8Array(data.length + 5);
  frame[0] = FRAME.chunk;
  new DataView(frame.buffer).setUint32(1, id);
  frame.set(data, 5);
  return frame;
}

export type Frame = { kind: 'control'; msg: Control } | { kind: 'chunk'; id: number; data: Uint8Array };

export class FrameDecoder {
  private parts: Uint8Array[] = [];
  private size = 0;

  push(frame: Uint8Array): Frame | null {
    const type = frame[0];
    if (type === FRAME.chunk && frame.length > 5) {
      const id = new DataView(frame.buffer, frame.byteOffset).getUint32(1);
      return { kind: 'chunk', id, data: frame.subarray(5) };
    }
    if (type !== FRAME.controlPart && type !== FRAME.controlEnd) throw new Error('quadro desconhecido');
    this.parts.push(frame.subarray(1));
    this.size += frame.length - 1;
    if (this.size > MAX_CONTROL) throw new Error('mensagem demasiado grande');
    if (type === FRAME.controlPart) return null;
    const whole = new Uint8Array(this.size);
    let at = 0;
    for (const p of this.parts) {
      whole.set(p, at);
      at += p.length;
    }
    this.parts = [];
    this.size = 0;
    return { kind: 'control', msg: JSON.parse(decoder.decode(whole)) as Control };
  }
}

const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i;

/** Os nomes vêm do outro dispositivo: nunca podem sair da pasta escolhida nem ser inválidos no Windows. */
export function safePath(path: string): string {
  const parts = path
    .split(/[/\\]+/)
    .map((p) => p.replace(/[\p{Cc}\p{Cf}<>:"|?*]/gu, '_').replace(/^\s+|[\s.]+$/g, '').slice(0, 180))
    .filter((p) => p !== '' && p !== '.' && p !== '..')
    .map((p) => (RESERVED.test(p) ? `_${p}` : p));
  return parts.slice(-32).join('/') || 'ficheiro';
}

/** "foto.jpg" → "foto (2).jpg" quando o nome já existe. */
export function numbered(path: string, n: number): string {
  const slash = path.lastIndexOf('/') + 1;
  const dot = path.lastIndexOf('.');
  return dot > slash ? `${path.slice(0, dot)} (${n})${path.slice(dot)}` : `${path} (${n})`;
}

export function validateOffer(files: unknown): FileMeta[] | null {
  if (!Array.isArray(files) || files.length === 0 || files.length > MAX_FILES) return null;
  const used = new Set<string>();
  const out: FileMeta[] = [];
  let total = 0;
  for (const f of files as Partial<FileMeta>[]) {
    if (!f || typeof f.path !== 'string' || f.path.length > 2048) return null;
    if (typeof f.size !== 'number' || !Number.isSafeInteger(f.size) || f.size < 0) return null;
    total += f.size;
    const base = safePath(f.path);
    let path = base;
    for (let n = 2; used.has(path.toLowerCase()); n++) path = numbered(base, n);
    used.add(path.toLowerCase());
    out.push({ path, size: f.size, type: typeof f.type === 'string' && /^[\w.+-]+\/[\w.+-]+$/.test(f.type) ? f.type : '' });
  }
  return Number.isSafeInteger(total) ? out : null;
}
