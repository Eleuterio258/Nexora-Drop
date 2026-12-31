import { numbered } from './protocol.ts';

/** Destino dos ficheiros recebidos. Um ficheiro só aparece no destino depois de verificado. */
export interface Sink {
  begin(path: string, type: string): Promise<void>;
  write(data: Uint8Array): Promise<void>;
  /** Devolve o conteúdo quando ficou no navegador, ou null quando já está na pasta escolhida. */
  finish(): Promise<Blob | null>;
  abort(): Promise<void>;
}

const FLUSH_BYTES = 4 * 1024 * 1024;

/** Junta os blocos em Blobs, que o navegador pode passar para o disco. */
export class BlobSink implements Sink {
  private parts: Blob[] = [];
  private pending: Uint8Array[] = [];
  private size = 0;
  private type = '';

  async begin(_path: string, type: string): Promise<void> {
    this.type = type;
    this.parts = [];
    this.pending = [];
    this.size = 0;
  }
  async write(data: Uint8Array): Promise<void> {
    this.pending.push(data);
    this.size += data.length;
    if (this.size >= FLUSH_BYTES) this.flush();
  }
  private flush(): void {
    this.parts.push(new Blob(this.pending as Uint8Array<ArrayBuffer>[]));
    this.pending = [];
    this.size = 0;
  }
  async finish(): Promise<Blob> {
    this.flush();
    const blob = new Blob(this.parts, { type: this.type });
    this.parts = [];
    return blob;
  }
  async abort(): Promise<void> {
    this.parts = [];
    this.pending = [];
  }
}

/** Escreve directamente numa pasta do computador, sem passar pela memória (Chrome e Edge, em HTTPS). */
export class FolderSink implements Sink {
  private stream: FileSystemWritableFileStream | null = null;
  private remove: (() => Promise<void>) | null = null;
  private readonly root: FileSystemDirectoryHandle;
  constructor(root: FileSystemDirectoryHandle) {
    this.root = root;
  }

  async begin(path: string): Promise<void> {
    const parts = path.split('/');
    const base = parts.pop()!;
    let dir = this.root;
    for (const p of parts) dir = await dir.getDirectoryHandle(p, { create: true });
    let name = base;
    for (let n = 2; await exists(dir, name); n++) name = numbered(base, n);
    const handle = await dir.getFileHandle(name, { create: true });
    this.remove = () => dir.removeEntry(name);
    this.stream = await handle.createWritable();
  }
  async write(data: Uint8Array): Promise<void> {
    await this.stream!.write(data as Uint8Array<ArrayBuffer>);
  }
  async finish(): Promise<null> {
    await this.stream!.close();
    this.stream = null;
    return null;
  }
  async abort(): Promise<void> {
    const stream = this.stream;
    if (!stream) return;
    this.stream = null;
    await stream.abort().catch(() => undefined);
    await this.remove?.().catch(() => undefined);
  }
}

async function exists(dir: FileSystemDirectoryHandle, name: string): Promise<boolean> {
  try {
    await dir.getFileHandle(name);
    return true;
  } catch (e) {
    return !(e instanceof DOMException && e.name === 'NotFoundError');
  }
}

type DirectoryPicker = (o: { id: string; mode: 'readwrite' }) => Promise<FileSystemDirectoryHandle>;
const picker = () => (window as unknown as { showDirectoryPicker?: DirectoryPicker }).showDirectoryPicker;

export const canPickFolder = () => typeof picker() === 'function';

/** Devolve null se a pessoa fechar o selector. */
export async function pickFolder(): Promise<FileSystemDirectoryHandle | null> {
  try {
    return await picker()!.call(window, { id: 'nexora', mode: 'readwrite' });
  } catch (e) {
    if (e instanceof DOMException && e.name === 'AbortError') return null;
    throw e;
  }
}
