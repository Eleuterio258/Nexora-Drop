import encodeQR from 'qr';
import { useEffect, useMemo, useState } from 'react';
import type { DropClient, Snapshot } from './lib/client.ts';
import { Scanner } from './Scanner.tsx';

const isLocal = /^(localhost|127\.|\[::1\])/.test(location.hostname);

/** Endereço que o outro dispositivo consegue abrir; "localhost" só existe neste computador. */
function shareUrl(shareOrigin: string | null): URL | null {
  if (!isLocal) return new URL(location.origin);
  if (!shareOrigin) return null;
  const url = new URL(shareOrigin);
  if (import.meta.env.DEV) url.port = location.port;
  return url;
}

export function Connect({ client, snap }: { client: DropClient; snap: Snapshot }) {
  // No telemóvel o mais comum é digitalizar; o QR próprio só aparece a pedido.
  const [showQr, setShowQr] = useState(() => matchMedia('(min-width: 900px)').matches);
  const [scanning, setScanning] = useState(false);
  const [code, setCode] = useState('');
  useEffect(() => {
    if (!showQr) return;
    client.showCode();
    return () => client.hideCode();
  }, [client, showQr]);

  const base = shareUrl(snap.shareOrigin);
  const value = snap.code?.value;
  const cells = useMemo(() => (base && value ? encodeQR(`${base.origin}/#c=${value}`, 'raw', { border: 4, ecc: 'medium' }) : null), [base?.origin, value]);

  const join = (digits: string) => {
    client.joinCode(digits);
    setCode('');
  };

  return (
    <section className="connect" aria-labelledby="connect-title">
      <h2 id="connect-title">Ligar outro dispositivo</h2>
      {showQr && (
        <div className="own-code">
          {cells ? (
            <svg className="qr" viewBox={`0 0 ${cells.length} ${cells.length}`} role="img" aria-label="QR Code de ligação" shapeRendering="crispEdges">
              <path d={cells.flatMap((row, y) => row.map((on, x) => (on ? `M${x} ${y}h1v1h-1z` : ''))).join('')} />
            </svg>
          ) : (
            base && <div className="qr pending" />
          )}
          <div>
            <p>{base ? 'Aponte a câmara do telemóvel, ou escreva este código no outro dispositivo:' : 'Escreva este código no outro dispositivo:'}</p>
            <p className="code">{value ? `${value.slice(0, 3)} ${value.slice(3)}` : '––– –––'}</p>
            {base && <p className="address">em <strong>{base.host}</strong></p>}
            {!base && <p className="address">Este computador não está ligado a uma rede local, por isso não há QR Code.</p>}
          </div>
        </div>
      )}
      <form
        className="join"
        onSubmit={(e) => {
          e.preventDefault();
          if (code.length === 6) join(code);
        }}
      >
        <label htmlFor="code">Código do outro dispositivo</label>
        <div className="join-row">
          <input
            id="code"
            inputMode="numeric"
            autoComplete="off"
            placeholder="000 000"
            value={code.length > 3 ? `${code.slice(0, 3)} ${code.slice(3)}` : code}
            onChange={(e) => setCode(e.target.value.replace(/\D/g, '').slice(0, 6))}
          />
          <button className="primary" disabled={code.length !== 6}>Ligar</button>
        </div>
      </form>
      <div className="connect-actions">
        <button className="secondary" onClick={() => setScanning(true)}>Digitalizar QR Code</button>
        <button className="text" onClick={() => setShowQr(!showQr)}>{showQr ? 'Esconder o meu código' : 'Mostrar o meu QR Code'}</button>
      </div>
      {scanning && (
        <Scanner
          onClose={() => setScanning(false)}
          onCode={(c) => {
            setScanning(false);
            join(c);
          }}
        />
      )}
    </section>
  );
}
