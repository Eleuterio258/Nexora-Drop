import { useEffect, useRef } from 'react';
import type { DropClient, Transfer } from './lib/client.ts';
import { countFiles, formatBytes } from './lib/files.ts';
import { canPickFolder, pickFolder } from './lib/sink.ts';

const LARGE = 1_000_000_000;
const SHOWN = 4;

export function Request({ client, transfer: t }: { client: DropClient; transfer: Transfer }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    dialog.current!.showModal();
    // O foco não começa em Aceitar nem em Recusar: um Enter já em curso não pode decidir.
    heading.current!.focus();
  }, []);

  const toFolder = async () => {
    try {
      const folder = await pickFolder();
      if (folder) client.accept(t.key, folder);
    } catch {
      client.notify('Não foi possível abrir essa pasta. Escolha outra.', 'error');
    }
  };

  return (
    <dialog
      ref={dialog}
      className="request"
      aria-labelledby="request-title"
      onCancel={(e) => {
        e.preventDefault();
        client.reject(t.key);
      }}
    >
      <h2 id="request-title" ref={heading} tabIndex={-1}>{t.peer.name} quer enviar-lhe {countFiles(t.files.length)}</h2>
      <ul className="request-files">
        {t.files.slice(0, SHOWN).map((f) => (
          <li key={f.path}><span className="path">{f.path}</span><span className="size">{formatBytes(f.size)}</span></li>
        ))}
        {t.files.length > SHOWN && <li>e mais {countFiles(t.files.length - SHOWN)}, {formatBytes(t.total)} no total</li>}
      </ul>
      <p className="verify">Se o outro ecrã mostrar as mesmas palavras, a ligação é segura: <strong>{t.words.join(', ')}</strong></p>
      {t.total > LARGE && (
        <p className="verify">
          {canPickFolder() ? 'É um envio grande. Guarde-o numa pasta para não encher a memória do navegador.' : 'É um envio grande e pode não caber na memória deste navegador.'}
        </p>
      )}
      <div className="request-actions">
        <button className="secondary" onClick={() => client.reject(t.key)}>Recusar</button>
        {canPickFolder() && <button className="secondary" onClick={() => void toFolder()}>Aceitar para uma pasta</button>}
        <button className="primary" onClick={() => client.accept(t.key)}>Aceitar</button>
      </div>
    </dialog>
  );
}
