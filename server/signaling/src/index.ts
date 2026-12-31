import { fileURLToPath } from 'node:url';
import { createApp } from './app.ts';
import { loadConfig } from './config.ts';

const config = loadConfig();
const webRoot = process.env.WEB_ROOT || fileURLToPath(new URL('../../../apps/web/dist', import.meta.url));
const app = createApp(config, webRoot);

app.server.listen(config.port, config.host, () => {
  console.log(`Nexora Drop em ${config.tlsCert ? 'https' : 'http'}://localhost:${config.port}`);
  if (app.shareOrigin) console.log(`Noutros dispositivos: ${app.shareOrigin}`);
});

for (const signal of ['SIGINT', 'SIGTERM'] as const) process.once(signal, () => void app.close().then(() => process.exit(0)));
