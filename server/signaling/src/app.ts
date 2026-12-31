import { createReadStream, readFileSync } from 'node:fs';
import { stat } from 'node:fs/promises';
import { createServer as createHttp, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import { createServer as createHttps } from 'node:https';
import { extname, join, normalize, sep } from 'node:path';
import { WebSocketServer } from 'ws';
import type { Config } from './config.ts';
import { Hub } from './hub.ts';
import { clientIp, lanAddress, networkKey } from './network.ts';

const TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2', '.json': 'application/json',
  '.webmanifest': 'application/manifest+json',
};

const HEADERS = {
  'Content-Security-Policy':
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' blob: data:; " +
    "connect-src 'self' ws: wss:; media-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
  'Permissions-Policy': 'camera=(self), microphone=(), geolocation=()',
};

async function serveStatic(root: string, req: IncomingMessage, res: ServerResponse): Promise<void> {
  if (req.method !== 'GET' && req.method !== 'HEAD') return void res.writeHead(405).end();
  let path: string;
  try {
    path = decodeURIComponent((req.url ?? '/').split('?')[0]!);
  } catch {
    return void res.writeHead(400).end();
  }
  if (path === '/healthz') return void res.writeHead(200, { 'Content-Type': 'text/plain' }).end('ok');
  const file = normalize(join(root, path === '/' ? 'index.html' : path));
  if (path.includes('\0') || !file.startsWith(root + sep)) return void res.writeHead(404).end();
  const info = await stat(file).catch(() => null);
  if (!info?.isFile()) return void res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' }).end('Não encontrado');
  res.writeHead(200, {
    ...HEADERS,
    'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream',
    'Content-Length': info.size,
    'Cache-Control': path.startsWith('/assets/') ? 'public, max-age=31536000, immutable' : 'no-cache',
  });
  if (req.method === 'HEAD') return void res.end();
  createReadStream(file).on('error', () => res.destroy()).pipe(res);
}

function originAllowed(req: IncomingMessage, config: Config): boolean {
  const origin = req.headers.origin;
  if (!origin) return true; // clientes que não são navegadores
  if (config.allowedOrigins.includes(origin) || origin === config.publicUrl) return true;
  try {
    return new URL(origin).host === req.headers.host;
  } catch {
    return false;
  }
}

export function createApp(config: Config, webRoot: string): { server: Server; close: () => Promise<void>; shareOrigin: string | null } {
  const tls = config.tlsCert && config.tlsKey ? { cert: readFileSync(config.tlsCert), key: readFileSync(config.tlsKey) } : null;
  const lan = lanAddress();
  const shareOrigin = config.publicUrl ?? (lan ? `${tls ? 'https' : 'http'}://${lan}:${config.port}` : null);
  const hub = new Hub(config, shareOrigin);
  const handler = (req: IncomingMessage, res: ServerResponse) => {
    serveStatic(webRoot, req, res).catch(() => (res.headersSent ? res.destroy() : res.writeHead(500).end()));
  };
  const server: Server = tls ? createHttps(tls, handler) : createHttp(handler);
  const wss = new WebSocketServer({ noServer: true, maxPayload: 128 * 1024, perMessageDeflate: false });
  let warned = false;

  server.on('upgrade', (req, socket, head) => {
    if (req.url?.split('?')[0] !== '/ws' || !originAllowed(req, config)) {
      socket.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      return;
    }
    const ip = clientIp(req, config.trustProxyHops);
    if (ip === null && !warned) {
      warned = true;
      console.warn('Aviso: proxy não declarado ou mal contado. Defina TRUST_PROXY_HOPS; até lá, a descoberta na rede fica desligada.');
    }
    wss.handleUpgrade(req, socket, head, (ws) => {
      if (ip === null) return hub.accept(ws, 'proxy', null);
      const network = networkKey(ip);
      hub.accept(ws, network === 'lan' ? ip : network, network);
    });
  });

  return {
    server,
    shareOrigin,
    close: () =>
      new Promise((resolve) => {
        hub.close();
        wss.close();
        server.close(() => resolve());
      }),
  };
}
