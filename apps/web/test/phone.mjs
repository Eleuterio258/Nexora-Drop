/** Um navegador sem app abre a página servida por um telemóvel e troca ficheiros com ele. */
import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const sha = (b) => createHash('sha256').update(b).digest('hex');
const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || undefined });
try {
  const page = await browser.newPage();
  await page.goto(process.argv[2]);
  const device = page.locator('.device', { hasText: 'Telemóvel' });
  await device.waitFor();
  for (const size of [0, 5_000_000]) {
    const path = join(mkdtempSync(join(tmpdir(), 'nexora-')), `ficheiro-${size}.bin`);
    writeFileSync(path, randomBytes(size));
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), device.click()]);
    await chooser.setFiles(path);
    await page.getByText(/quer enviar-lhe 1 ficheiro/).waitFor();
    const download = page.waitForEvent('download');
    await page.getByRole('button', { name: 'Aceitar', exact: true }).click();
    assert.equal(sha(readFileSync(await (await download).path())), sha(readFileSync(path)));
  }
} finally {
  await browser.close();
}
