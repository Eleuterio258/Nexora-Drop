import type { Profile } from './signaling.ts';

const BIRDS = ['Garça', 'Flamingo', 'Andorinha', 'Pelicano', 'Coruja', 'Tucano', 'Gaivota', 'Canário', 'Falcão', 'Pardal', 'Cegonha', 'Papagaio', 'Rola', 'Íbis', 'Melro', 'Poupa'];
const KEY = 'nexora.profile';

function detect(): Pick<Profile, 'kind' | 'os'> {
  const ua = navigator.userAgent;
  const touchMac = /Macintosh/.test(ua) && navigator.maxTouchPoints > 1; // o iPad apresenta-se como Mac
  if (/iPad/.test(ua) || touchMac) return { kind: 'tablet', os: 'iPad' };
  if (/iPhone|iPod/.test(ua)) return { kind: 'phone', os: 'iPhone' };
  if (/Android/.test(ua)) return { kind: /Mobile/.test(ua) ? 'phone' : 'tablet', os: 'Android' };
  if (/Windows/.test(ua)) return { kind: 'computer', os: 'Windows' };
  if (/Macintosh/.test(ua)) return { kind: 'computer', os: 'Mac' };
  if (/CrOS/.test(ua)) return { kind: 'computer', os: 'ChromeOS' };
  return { kind: 'computer', os: 'Linux' };
}

export function loadProfile(): Profile {
  let saved: Partial<Profile> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Profile>;
  } catch { /* usa os valores iniciais */ }
  const random = BIRDS[crypto.getRandomValues(new Uint8Array(1))[0]! % BIRDS.length]!;
  const profile: Profile = {
    ...detect(),
    name: typeof saved.name === 'string' && saved.name ? saved.name : random,
    visible: saved.visible !== false,
  };
  saveProfile(profile);
  return profile;
}

export function saveProfile(p: Profile): void {
  try {
    localStorage.setItem(KEY, JSON.stringify({ name: p.name, visible: p.visible }));
  } catch { /* dura só esta visita */ }
}
