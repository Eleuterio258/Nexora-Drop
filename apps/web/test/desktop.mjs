/** Transferências entre um Chromium e o motor em Rust da aplicação desktop, na página que ela serve. */
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const PORT = 18789;
const root = fileURLToPath(new URL('../../..', import.meta.url));
const bin = process.env.NEXORA_SERVER_BIN || join(root, 'target/debug/examples/echo');
const server = spawn(bin, [], { stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, PORT: String(PORT) } });
process.once('exit', () => server.kill());
const folder = await new Promise((ok) => server.stdout.once('data', (d) => ok(/pasta (.*)/.exec(d)[1])));
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined });
const dir = mkdtempSync(join(tmpdir(), 'nexora-'));
const sha = (b) => createHash('sha256').update(b).digest('hex');

try {
  const page = await browser.newPage();
  page.on('pageerror', (e) => { throw e; });
  await page.goto(`http://localhost:${PORT}/`);
  const device = page.locator('.device', { hasText: 'Computador Rust' });
  await device.waitFor();

  const send = async (files, select = files) => {
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), device.click()]);
    await chooser.setFiles(select);
  };
  const accept = page.getByRole('button', { name: 'Aceitar', exact: true });

  for (const size of [0, 1, 65_472, 65_473, 60_000_000]) {
    const path = join(dir, `ficheiro-${size}.bin`);
    writeFileSync(path, randomBytes(size));
    const start = Date.now();
    await send([path]);
    await page.getByText(/quer enviar-lhe 1 ficheiro/).waitFor();
    const download = page.waitForEvent('download');
    await accept.click();
    assert.equal(sha(readFileSync(await (await download).path())), sha(readFileSync(path)));
    console.log(`ok  ${size} bytes, ida e volta em ${Date.now() - start} ms`);
  }

  // Dois envios com o mesmo nome: o segundo não substitui o primeiro.
  const again = join(dir, 'ficheiro-1.bin');
  await send([again]);
  await accept.click();
  assert.ok(existsSync(join(folder, 'ficheiro-1 (2).bin')));
  console.log('ok  não substitui ficheiros');

  mkdirSync(join(dir, 'férias/dia 1'), { recursive: true });
  writeFileSync(join(dir, 'férias/a.txt'), 'a');
  writeFileSync(join(dir, 'férias/dia 1/b.txt'), 'b');
  const [folderChooser] = await Promise.all([page.waitForEvent('filechooser'), page.getByRole('button', { name: 'Escolher pasta' }).click()]);
  await folderChooser.setFiles(join(dir, 'férias'));
  await device.click();
  await page.getByText(/quer enviar-lhe 2 ficheiros/).waitFor();
  assert.equal(await page.locator('.request-files .path').allInnerTexts().then((t) => t.join()), 'férias/a.txt,férias/dia 1/b.txt');
  await page.getByRole('button', { name: 'Recusar' }).click();
  assert.equal(readFileSync(join(folder, 'férias/dia 1/b.txt'), 'utf8'), 'b');
  console.log('ok  pastas nos dois sentidos');

  const big = join(dir, 'grande.bin');
  writeFileSync(big, randomBytes(400_000_000));
  await send([big]);
  await page.waitForFunction(() => /^[1-9]\d?%$/.test(document.querySelector('.device .label')?.textContent ?? ''));
  await page.getByRole('button', { name: 'Cancelar' }).click();
  const leftovers = () => readdirSync(folder).filter((f) => f.startsWith('.nexora') || f.startsWith('grande'));
  for (let i = 0; i < 50 && leftovers().length > 0; i++) await page.waitForTimeout(100);
  assert.deepEqual(leftovers(), []);
  await send([again]);
  await accept.click();
  console.log('ok  cancelar limpa o ficheiro incompleto e a ligação continua boa');
} catch (e) {
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser.close();
  server.kill();
}
