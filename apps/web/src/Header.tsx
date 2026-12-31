import { useState } from 'react';
import type { DropClient } from './lib/client.ts';
import type { Profile } from './lib/signaling.ts';

export function Header({ client, profile, online }: { client: DropClient; profile: Profile; online: boolean }) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    const name = draft?.trim();
    if (name && name !== profile.name) client.updateProfile({ name });
    setDraft(null);
  };
  return (
    <header className="header">
      <p className="wordmark">
        <img src="/icon.svg" alt="" width="32" height="32" />
        Nexora Drop
      </p>
      <div className="me">
        <label className="name">
          <span>Este dispositivo</span>
          <input
            value={draft ?? profile.name}
            maxLength={40}
            autoComplete="off"
            onChange={(e) => setDraft(e.target.value)}
            onBlur={commit}
            onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
          />
        </label>
        <label className="switch">
          <input type="checkbox" role="switch" checked={profile.visible} onChange={(e) => client.updateProfile({ visible: e.target.checked })} />
          <span>{profile.visible ? 'Visível na rede' : 'Oculto na rede'}</span>
        </label>
      </div>
      {!online && <p className="offline" role="status">Sem ligação ao servidor. A tentar de novo…</p>}
    </header>
  );
}
