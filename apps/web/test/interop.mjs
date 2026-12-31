/**
 * Arranca o servidor e um navegador que aceita e devolve tudo, e corre os testes da app móvel contra eles.
 * Precisa de Flutter e da aplicação web compilada. Argumentos: comando alternativo para os testes.
 */
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { createBLAKE3 } from 'hash-wasm';
import { chromium } from 'playwright';

const PORT = 18788;
const url = `http://localhost:${PORT}`;
const root = fileURLToPath(new URL('../../..', import.meta.url));
// NEXORA_SERVER_BIN corre os mesmos testes contra o servidor em Rust.
const bin = process.env.NEXORA_SERVER_BIN;
const server = spawn(bin || process.execPath, bin ? [] : ['server/signaling/dist/index.js'], {
  cwd: root, stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, PORT: String(PORT), STUN_URLS: '' },
});
process.once('exit', () => server.kill());
await new Promise((ok) => server.stdout.once('data', ok));

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined });
const page = await browser.newPage();
// Este token dá um identificador a meio do intervalo, para a app fazer os dois papéis em poucas rondas.
await page.addInitScript(() => {
  sessionStorage.setItem('nexora.token', '0000000000000000000000000000000000000000000000000000000000000026');
  localStorage.setItem('nexora.profile', JSON.stringify({ name: 'Navegador', visible: true }));
});
page.on('pageerror', (e) => console.error('navegador:', e.message));
const hasher = await createBLAKE3();
await page.exposeFunction('checkName', async (name, base64) => {
  const ok = `${hasher.init().update(Buffer.from(base64, 'base64')).digest('hex')}.bin` === name;
  if (!ok) console.error('conteúdo diferente em', name);
  return ok;
});
await page.goto(`${url}/?interop`);
await page.evaluate(() => {
  const client = window.nexora;
  const seen = new Set();
  client.subscribe(async () => {
    for (const t of client.getSnapshot().transfers) {
      if (t.direction !== 'receive') continue;
      if (t.state === 'waiting') queueMicrotask(() => client.accept(t.key));
      if (t.state !== 'done' || seen.has(t.key)) continue;
      seen.add(t.key);
      const back = [];
      for (const f of t.files) {
        const name = f.path.split('/').pop();
        const data = await new Promise((ok) => {
          const r = new FileReader();
          r.onload = () => ok(r.result.slice(r.result.indexOf(',') + 1));
          r.readAsDataURL(f.blob);
        });
        if (!(await window.checkName(name, f.blob.size ? data : ''))) return;
        back.push({ file: new File([f.blob], name), path: f.path });
      }
      client.send(t.peer, back);
    }
  });
});

const [command, ...args] = process.argv.length > 2 ? process.argv.slice(2) : ['flutter', 'test', '--concurrency=1', 'test/interop_test.dart', 'test/other_devices_test.dart'];
const tests = spawn(command, args, {
  cwd: `${root}/apps/flutter_app`, stdio: 'inherit', env: { ...process.env, NEXORA_INTEROP: url },
});
process.exitCode = await new Promise((ok) => tests.once('exit', (code) => ok(code ?? 1)));
await browser.close();
server.kill();
