import { useState, type DragEvent } from 'react';
import type { PeerInfo } from '../../../server/signaling/src/messages.ts';
import type { Transfer } from './lib/client.ts';

interface Props {
  peer: PeerInfo;
  transfer: Transfer | undefined;
  trayCount: number;
  dragging: boolean;
  onActivate(): void;
  onDrop(e: DragEvent): void;
}

/** O próprio ecrã desenhado enche-se à medida que os ficheiros passam. */
export function Device({ peer, transfer, trayCount, dragging, onActivate, onDrop }: Props) {
  const [over, setOver] = useState(false);
  const percent = transfer?.state === 'active' ? (transfer.total === 0 ? 100 : Math.floor((transfer.bytes / transfer.total) * 100)) : 0;

  let label = trayCount > 0 ? 'Enviar aqui' : 'Enviar';
  if (dragging) label = over ? 'Largue' : 'Enviar aqui';
  else if (transfer?.state === 'connecting') label = 'A ligar…';
  else if (transfer?.state === 'waiting') label = transfer.direction === 'send' ? 'À espera de resposta' : 'Quer enviar';
  else if (transfer?.state === 'active') label = `${percent}%`;

  const ready = trayCount > 0 || dragging;
  return (
    <li>
      <button
        className={`device ${peer.kind}${ready ? ' ready' : ''}${over ? ' over' : ''}`}
        onClick={onActivate}
        onDragEnter={() => setOver(true)}
        onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOver(false)}
        onDrop={(e) => {
          setOver(false);
          onDrop(e);
        }}
      >
        <span className="shape">
          <span className="screen">
            <span className="fill" style={{ transform: `scaleY(${percent / 100})` }} />
            <span className={transfer?.state === 'active' && !dragging ? 'label big' : 'label'}>{label}</span>
          </span>
        </span>
        <span className="peer-name">{peer.name}</span>
        <span className="peer-os">{peer.os}</span>
      </button>
    </li>
  );
}
