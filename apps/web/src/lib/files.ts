import { downloadZip } from 'client-zip';

export interface Picked {
  file: File;
  path: string;
}

export const fromInput = (list: FileList | null): Picked[] =>
  Array.from(list ?? [], (file) => ({ file, path: file.webkitRelativePath || file.name }));

/** Percorre também as pastas largadas na página. */
export async function fromDrop(data: DataTransfer): Promise<Picked[]> {
  // As entradas têm de ser lidas antes do primeiro await: depois disso o navegador esvazia-as.
  const entries = Array.from(data.items, (i) => (i.kind === 'file' ? i.webkitGetAsEntry() : null)).filter((e) => e !== null);
  if (entries.length === 0) return Array.from(data.files, (file) => ({ file, path: file.name }));
  const out: Picked[] = [];
  const walk = async (entry: FileSystemEntry): Promise<void> => {
    if (entry.isFile) {
      const file = await new Promise<File>((ok, fail) => (entry as FileSystemFileEntry).file(ok, fail));
      out.push({ file, path: entry.fullPath.replace(/^\//, '') });
      return;
    }
    const reader = (entry as FileSystemDirectoryEntry).createReader();
    for (;;) {
      const batch = await new Promise<FileSystemEntry[]>((ok, fail) => reader.readEntries(ok, fail));
      if (batch.length === 0) return;
      for (const child of batch) await walk(child);
    }
  };
  for (const entry of entries) await walk(entry);
  return out;
}

export function download(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export async function downloadAll(files: { path: string; blob: Blob }[]): Promise<void> {
  const zip = await downloadZip(files.map((f) => ({ name: f.path, input: f.blob, lastModified: new Date() }))).blob();
  download(zip, 'Nexora Drop.zip');
}

const asShareData = (files: { path: string; blob: Blob }[]): ShareData => ({
  files: files.map((f) => new File([f.blob], f.path.split('/').pop()!, { type: f.blob.type })),
});

/** No telemóvel, a folha de partilha é o caminho para as Fotos e para outras aplicações. */
export function canShare(files: { path: string; blob: Blob }[]): boolean {
  if (files.length === 0 || files.length > 50 || !matchMedia('(pointer: coarse)').matches) return false;
  try {
    return navigator.canShare?.(asShareData(files)) ?? false;
  } catch {
    return false;
  }
}

export async function share(files: { path: string; blob: Blob }[]): Promise<void> {
  try {
    await navigator.share(asShareData(files));
  } catch (e) {
    if (!(e instanceof DOMException && e.name === 'AbortError')) throw e;
  }
}

const number = new Intl.NumberFormat('pt-PT', { maximumFractionDigits: 1 });
export function formatBytes(n: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) {
    n /= 1000;
    i++;
  }
  return `${number.format(i < 2 ? Math.round(n) : n)} ${units[i]}`;
}

export const countFiles = (n: number) => (n === 1 ? '1 ficheiro' : `${n} ficheiros`);
