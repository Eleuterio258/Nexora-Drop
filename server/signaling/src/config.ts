import { createHmac } from 'node:crypto';
import type { IceServer } from './messages.ts';

const list = (v: string | undefined) => (v ?? '').split(',').map((s) => s.trim()).filter(Boolean);
const int = (name: string, v: string | undefined, fallback: number) => {
  if (v === undefined || v === '') return fallback;
  const n = Number(v);
  if (!Number.isInteger(n) || n < 0) throw new Error(`${name} tem de ser um número inteiro não negativo (recebido: ${v})`);
  return n;
};

export interface Config {
  port: number;
  host: string;
  publicUrl: string | null;
  allowedOrigins: string[];
  trustProxyHops: number;
  stunUrls: string[];
  turnUrls: string[];
  turnSecret: string | null;
  relayMaxBytes: number;
  maxConnectionsPerIp: number;
  codeTtlMs: number;
  tlsCert: string | null;
  tlsKey: string | null;
}

export function loadConfig(env: NodeJS.ProcessEnv = process.env): Config {
  const config: Config = {
    port: int('PORT', env.PORT, 8787),
    host: env.HOST || '0.0.0.0',
    publicUrl: env.PUBLIC_URL ? new URL(env.PUBLIC_URL).origin : null,
    allowedOrigins: list(env.ALLOWED_ORIGINS),
    trustProxyHops: int('TRUST_PROXY_HOPS', env.TRUST_PROXY_HOPS, 0),
    stunUrls: env.STUN_URLS === undefined ? ['stun:stun.l.google.com:19302'] : list(env.STUN_URLS),
    turnUrls: list(env.TURN_URLS),
    turnSecret: env.TURN_SECRET || null,
    relayMaxBytes: int('RELAY_MAX_MB', env.RELAY_MAX_MB, 2048) * 1024 * 1024,
    maxConnectionsPerIp: int('MAX_CONNECTIONS_PER_IP', env.MAX_CONNECTIONS_PER_IP, 100),
    codeTtlMs: int('CODE_TTL_SECONDS', env.CODE_TTL_SECONDS, 300) * 1000,
    tlsCert: env.TLS_CERT || null,
    tlsKey: env.TLS_KEY || null,
  };
  if (config.turnUrls.length > 0 && !config.turnSecret) throw new Error('TURN_URLS precisa de TURN_SECRET');
  if (Boolean(config.tlsCert) !== Boolean(config.tlsKey)) throw new Error('TLS_CERT e TLS_KEY têm de ser definidos em conjunto');
  return config;
}

/** Credenciais TURN temporárias, no formato `use-auth-secret` do coturn. */
export function iceServers(config: Config, clientId: string, now = Date.now()): IceServer[] {
  const servers: IceServer[] = [];
  if (config.stunUrls.length > 0) servers.push({ urls: config.stunUrls });
  if (config.turnUrls.length > 0 && config.turnSecret) {
    const username = `${Math.floor(now / 1000) + 12 * 3600}:${clientId}`;
    const credential = createHmac('sha1', config.turnSecret).update(username).digest('base64');
    servers.push({ urls: config.turnUrls, username, credential });
  }
  return servers;
}
