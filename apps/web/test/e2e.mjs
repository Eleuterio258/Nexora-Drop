/**
 * Transferências reais entre dois navegadores, contra a aplicação já compilada (`npm run build`).
 * CHROME_PATH escolhe outro Chrome; SHOTS=pasta guarda capturas de ecrã.
 */
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, devices } from 'playwright';
import decodeQR from 'qr/decode.js';

const PORT = 18787;
const URL_ = `http://localhost:${PORT}/`;
/** Sem HTTPS nem localhost, como numa rede doméstica (o Chrome do teste resolve este IP para 127.0.0.1): o navegador esconde crypto.subtle, câmara e pastas. */
const LAN = `http://192.168.77.1:${PORT}/`;
const root = fileURLToPath(new URL('../../..', import.meta.url));
const dir = mkdtempSync(join(tmpdir(), 'nexora-'));
const shots = process.env.SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const sha = (b) => createHash('sha256').update(b).digest('hex');
const make = (name, size) => {
  const data = randomBytes(size);
  const path = join(dir, name);
  writeFileSync(path, data);
  return { path, name, sha: sha(data) };
};

// NEXORA_SERVER_BIN corre os mesmos testes contra o servidor em Rust.
const bin = process.env.NEXORA_SERVER_BIN;
const server = spawn(bin || process.execPath, bin ? [] : ['server/signaling/dist/index.js'], {
  cwd: root, stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, PORT: String(PORT), STUN_URLS: '', PUBLIC_URL: LAN },
});
await new Promise((ok, fail) => {
  server.stdout.once('data', ok);
  server.once('exit', () => fail(new Error('o servidor não arrancou')));
});
process.once('exit', () => server.kill());
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined, args: ['--host-resolver-rules=MAP 192.168.77.1 127.0.0.1'] });

const problems = [];
async function open(name, options = {}, query = '', hash = '', origin = URL_) {
  const context = await browser.newContext({ locale: 'pt-PT', viewport: { width: 1280, height: 860 }, ...options });
  await context.addInitScript((p) => { if (!localStorage.getItem('nexora.profile')) localStorage.setItem('nexora.profile', p); }, JSON.stringify({ name, visible: options.visible !== false }));
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push(`${name}: ${e.message}`));
  page.on('console', (m) => m.type() === 'error' && problems.push(`${name}: ${m.text()}`));
  page.codes = 0;
  page.on('websocket', (ws) => ws.on('framereceived', ({ payload }) => {
    if (typeof payload === 'string' && payload.startsWith('{"t":"code"')) page.codes++;
  }));
  await page.goto(origin + query + hash);
  return page;
}
const device = (page, name) => page.locator('.device', { hasText: name });
const shot = (page, name) => (shots ? page.screenshot({ path: join(shots, `${name}.png`), fullPage: true }) : undefined);
async function sendTo(page, name, files) {
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), device(page, name).click()]);
  await chooser.setFiles(files.map((f) => f.path));
}
async function step(name, run) {
  const start = Date.now();
  await run();
  console.log(`ok  ${name} (${((Date.now() - start) / 1000).toFixed(1)} s)`);
}

try {
  const pc = await open('Escritório');
  const phone = await open('Telefone da Ana', { ...devices['Pixel 7'] });
  await shot(await open('Sozinho', { visible: false }), 'vazio');
  await device(phone, 'Escritório').waitFor();

  await step('PC para telemóvel, ligação directa, um ficheiro', async () => {
    const f = make('fotografia.jpg', 30_000_000);
    await sendTo(pc, 'Telefone da Ana', [f]);
    await phone.getByRole('heading', { name: /quer enviar-lhe 1 ficheiro/ }).waitFor();
    const words = await phone.locator('.request .verify strong').first().innerText();
    assert.equal(await pc.locator('.transfer .verify strong').innerText(), words);
    assert.match(await pc.locator('.transfer .verify').innerText(), /directa/);
    await shot(phone, 'telemovel-pedido');
    await shot(pc, 'pc-espera');
    const download = phone.waitForEvent('download');
    await phone.getByRole('button', { name: 'Aceitar', exact: true }).click();
    assert.equal(sha(readFileSync(await (await download).path())), f.sha);
    await pc.getByText(/^Entregue/).waitFor();
  });

  await step('telemóvel para PC, vários ficheiros e um vazio, em .zip', async () => {
    const files = [make('a.pdf', 200_001), make('b.bin', 0), make('c ção.txt', 70_000)];
    await sendTo(phone, 'Escritório', files);
    await pc.getByRole('button', { name: 'Aceitar', exact: true }).click();
    const button = pc.getByRole('button', { name: 'Guardar tudo (.zip)' });
    await button.waitFor();
    const download = pc.waitForEvent('download');
    await button.click();
    const zip = readFileSync(await (await download).path());
    for (const f of files) assert.ok(zip.includes(Buffer.from(f.name)));
    assert.ok(zip.includes(readFileSync(files[0].path)));
  });

  await step('arrastar para cima de um dispositivo', async () => {
    const data = await pc.evaluateHandle(() => {
      const d = new DataTransfer();
      d.items.add(new File(['olá'], 'nota.txt', { type: 'text/plain' }));
      return d;
    });
    await device(pc, 'Telefone da Ana').dispatchEvent('drop', { dataTransfer: data });
    await phone.getByRole('button', { name: 'Recusar' }).click();
    await pc.getByText('Telefone da Ana recusou').waitFor();
  });

  await step('cancelar a meio e reutilizar a mesma ligação', async () => {
    const big = make('grande.bin', 150_000_000);
    await sendTo(pc, 'Telefone da Ana', [big]);
    await phone.getByRole('button', { name: 'Aceitar', exact: true }).click();
    await pc.waitForFunction(() => [...document.querySelectorAll('.device .label')].some((l) => /^[1-9]\d?%$/.test(l.textContent)));
    await shot(pc, 'pc-progresso');
    await shot(phone, 'telemovel-progresso');
    await phone.getByRole('button', { name: 'Cancelar' }).click();
    await pc.getByText('Cancelado').waitFor();
    const f = make('depois.bin', 20_000_000);
    await sendTo(pc, 'Telefone da Ana', [f]);
    const download = phone.waitForEvent('download');
    await phone.getByRole('button', { name: 'Aceitar', exact: true }).click();
    assert.equal(sha(readFileSync(await (await download).path())), f.sha);
  });

  await step('o QR Code leva ao endereço da rede com o código', async () => {
    const page = await open('Com QR', { visible: false });
    const { size, path } = await page.locator('svg.qr:has(path)').evaluate((svg) => ({ size: svg.viewBox.baseVal.width, path: svg.querySelector('path').getAttribute('d') }));
    const scale = 6, side = (size + 8) * scale;
    const data = new Uint8Array(side * side * 4).fill(255);
    for (const [, x, y] of path.matchAll(/M(\d+) (\d+)/g))
      for (let i = 0; i < scale * scale; i++) {
        const at = (((+y + 4) * scale + Math.floor(i / scale)) * side + (+x + 4) * scale + (i % scale)) * 4;
        data.fill(0, at, at + 3);
      }
    const code = (await page.locator('.code').innerText()).replace(/\D/g, '');
    await page.waitForTimeout(300);
    assert.equal(page.codes, 1, 'um segundo código anula o que já está no ecrã');
    assert.equal(decodeQR({ width: side, height: side, data }), `${LAN}#c=${code}`);
    await page.context().close();
  });

  await step('HTTP na rede local: cifra e ligação directa sem contexto seguro', async () => {
    const a = await open('LAN 1', { visible: false }, '', '', LAN);
    assert.equal(await a.evaluate(() => isSecureContext), false);
    const code = (await a.locator('.code').filter({ hasText: /\d/ }).innerText()).replace(/\D/g, '');
    const b = await open('LAN 2', { visible: false }, '', '', LAN);
    await b.getByLabel('Código do outro dispositivo').fill(code);
    await b.getByRole('button', { name: 'Ligar', exact: true }).click();
    const f = make('lan.bin', 10_000_000);
    await sendTo(b, 'LAN 1', [f]);
    const download = a.waitForEvent('download');
    await a.getByRole('button', { name: 'Aceitar', exact: true }).click();
    assert.equal(sha(readFileSync(await (await download).path())), f.sha);
    await a.context().close();
    await b.context().close();
  });

  await step('gravar directamente numa pasta, sem substituir ficheiros', async () => {
    await phone.evaluate(() => { window.showDirectoryPicker = () => navigator.storage.getDirectory(); });
    const f = make('pasta.bin', 5_000_000);
    for (let n = 1; n <= 2; n++) {
      await sendTo(pc, 'Telefone da Ana', [f]);
      await phone.getByRole('button', { name: 'Aceitar para uma pasta' }).click();
      await phone.getByText(/^Guardado na pasta/).nth(n - 1).waitFor();
    }
    const saved = await phone.evaluate(async () => {
      const out = [];
      for await (const [name, h] of (await navigator.storage.getDirectory()).entries()) out.push([name, (await h.getFile()).size]);
      return out.sort();
    });
    assert.deepEqual(saved, [['pasta (2).bin', 5_000_000], ['pasta.bin', 5_000_000]]);
  });

  await step('código de ligação entre dispositivos ocultos, pelo servidor', async () => {
    const a = await open('Remetente', { visible: false }, '?transport=relay');
    const code = (await a.locator('.code').filter({ hasText: /\d/ }).innerText()).replace(/\D/g, '');
    const b = await open('Destino', { visible: false }, '?transport=relay', `#c=${code}`);
    await device(a, 'Destino').waitFor();
    assert.equal(await a.locator('.device').count(), 1);
    for (const [from, to, name] of [[a, b, 'Destino'], [b, a, 'Remetente']]) {
      const f = make(`relay-${name}.bin`, 40_000_000);
      await sendTo(from, name, [f]);
      const download = to.waitForEvent('download');
      await to.getByRole('button', { name: 'Aceitar', exact: true }).click();
      assert.match(await from.locator('.transfer .verify').first().innerText(), /Pelo servidor/);
      assert.equal(sha(readFileSync(await (await download).path())), f.sha);
    }
  });

  await step('o outro dispositivo fecha a página a meio', async () => {
    await sendTo(pc, 'Telefone da Ana', [make('perdido.bin', 150_000_000)]);
    await phone.getByRole('button', { name: 'Aceitar', exact: true }).click();
    await pc.waitForFunction(() => [...document.querySelectorAll('.device .label')].some((l) => /^[1-9]\d?%$/.test(l.textContent)));
    await phone.context().close();
    await pc.getByText(/A ligação caiu/).waitFor({ timeout: 30_000 });
    await pc.getByRole('button', { name: 'Enviar de novo' }).first().waitFor();
    await shot(pc, 'pc-lista');
  });

  await step('a página cabe em ecrãs estreitos', async () => {
    for (const width of [320, 390, 768, 1024]) {
      const page = await open('Largura', { visible: false, viewport: { width, height: 800 } });
      await page.locator('.connect').waitFor();
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `transborda a ${width}px`);
      await page.context().close();
    }
    const dark = await open('Tablet', { ...devices['iPad (gen 7)'], defaultBrowserType: undefined, colorScheme: 'dark' });
    await device(dark, 'Escritório').waitFor();
    await dark.getByRole('button', { name: 'Mostrar o meu QR Code' }).click();
    await dark.locator('svg.qr').waitFor();
    await shot(dark, 'tablet-escuro');
  });

  assert.deepEqual(problems, []);
  console.log('Tudo certo.');
} catch (e) {
  console.error(e, problems);
  for (const [i, c] of browser.contexts().entries()) for (const p of c.pages()) if (shots) await p.screenshot({ path: join(shots, `falha-${i}.png`) }).catch(() => undefined);
  process.exitCode = 1;
} finally {
  await browser.close();
  server.kill();
}
