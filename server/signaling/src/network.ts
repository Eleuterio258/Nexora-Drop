import { isIP, isIPv4 } from 'node:net';
import type { IncomingMessage } from 'node:http';
import { networkInterfaces } from 'node:os';

function normalize(address: string): string {
  const ip = address.split('%')[0]!.toLowerCase();
  const mapped = /^::ffff:(\d+\.\d+\.\d+\.\d+)$/.exec(ip);
  return mapped ? mapped[1]! : ip;
}

/**
 * IP do cliente. Com `hops` proxies de confiança, lê X-Forwarded-For a contar da direita,
 * porque só essas entradas foram escritas por proxies nossos.
 * Devolve null quando há um proxy não declarado: nesse caso o IP visível é o do proxy, e
 * usá-lo juntaria desconhecidos na mesma "rede".
 */
export function clientIp(req: IncomingMessage, hops: number): string | null {
  const header = req.headers['x-forwarded-for'];
  const forwarded = (Array.isArray(header) ? header.join(',') : (header ?? ''))
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
  if (hops === 0) {
    return forwarded.length > 0 ? null : normalize(req.socket.remoteAddress ?? '');
  }
  const candidate = forwarded.at(-hops);
  return candidate && isIP(candidate) ? normalize(candidate) : null;
}

export function isPrivate(ip: string): boolean {
  if (isIPv4(ip)) {
    const [a, b] = ip.split('.').map(Number) as [number, number];
    return a === 10 || a === 127 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254);
  }
  return ip === '::1' || /^f[cd]/.test(ip) || /^fe[89ab]/.test(ip);
}

function ipv6Prefix64(ip: string): string {
  const [head = '', tail = ''] = ip.split('::');
  const left = head ? head.split(':') : [];
  const right = tail ? tail.split(':') : [];
  const groups = ip.includes('::')
    ? [...left, ...Array<string>(Math.max(0, 8 - left.length - right.length)).fill('0'), ...right]
    : left;
  return groups.slice(0, 4).map((g) => parseInt(g, 16).toString(16)).join(':');
}

/** Chave que agrupa dispositivos na mesma rede. */
export function networkKey(ip: string): string {
  if (isPrivate(ip)) return 'lan';
  return isIPv4(ip) ? ip : `${ipv6Prefix64(ip)}::/64`;
}

/** Primeiro IPv4 privado desta máquina, para o QR Code funcionar quando se abre por localhost. */
export function lanAddress(): string | null {
  const found: string[] = [];
  for (const [name, list] of Object.entries(networkInterfaces())) {
    if (/^(docker|br-|veth|virbr|vEthernet)/i.test(name)) continue;
    for (const a of list ?? []) if (a.family === 'IPv4' && !a.internal && isPrivate(a.address)) found.push(a.address);
  }
  return found.find((a) => a.startsWith('192.168.')) ?? found[0] ?? null;
}
