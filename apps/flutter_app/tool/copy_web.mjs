/** Copia a página web compilada para dentro da app móvel, sem deixar ficheiros de versões anteriores. */
import { cpSync, readdirSync, unlinkSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const from = fileURLToPath(new URL('../../web/dist', import.meta.url));
const to = fileURLToPath(new URL('../assets/web', import.meta.url));
for (const dir of [to, join(to, 'assets')]) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.isFile() && entry.name !== '.gitkeep') unlinkSync(join(dir, entry.name));
  }
}
cpSync(from, to, { recursive: true });
console.log('Página web incluída na app móvel.');
