import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type DragEvent } from 'react';
import type { PeerInfo } from '../../../server/signaling/src/messages.ts';
import { Connect } from './Connect.tsx';
import { Device } from './Device.tsx';
import { Header } from './Header.tsx';
import type { DropClient } from './lib/client.ts';
import { countFiles, formatBytes, fromDrop, fromInput, type Picked } from './lib/files.ts';
import { Request } from './Request.tsx';
import { Transfers } from './Transfers.tsx';

const canPickFolders = 'webkitdirectory' in document.createElement('input') && !/iP(hone|ad|od)/.test(navigator.userAgent);
const isTouch = matchMedia('(pointer: coarse)').matches;

export function App({ client }: { client: DropClient }) {
  const s = useSyncExternalStore(client.subscribe, client.getSnapshot);
  const [tray, setTray] = useState<Picked[]>([]);
  const [dragging, setDragging] = useState(false);
  const fileInput = useRef<HTMLInputElement>(null);
  const folderInput = useRef<HTMLInputElement>(null);
  /** Dispositivo que abriu o selector: os ficheiros seguem logo para ele. */
  const target = useRef<PeerInfo | null>(null);
  const dragDepth = useRef(0);

  const add = useCallback((picked: Picked[]) => {
    if (picked.length > 0) setTray((old) => [...old, ...picked]);
  }, []);

  useEffect(() => {
    const join = () => {
      const code = /^#c=(\d{6})$/.exec(location.hash)?.[1];
      if (!code) return;
      history.replaceState(null, '', location.pathname + location.search);
      client.joinCode(code);
    };
    const paste = (e: ClipboardEvent) => {
      if (e.clipboardData?.files.length) add(fromInput(e.clipboardData.files));
    };
    const focus = () => {
      if (document.visibilityState === 'visible') document.title = 'Nexora Drop';
    };
    join();
    window.addEventListener('hashchange', join);
    window.addEventListener('paste', paste);
    document.addEventListener('visibilitychange', focus);
    return () => {
      window.removeEventListener('hashchange', join);
      window.removeEventListener('paste', paste);
      document.removeEventListener('visibilitychange', focus);
    };
  }, [client, add]);

  const choose = (peer: PeerInfo | null, input = fileInput) => {
    target.current = peer;
    input.current!.value = '';
    input.current!.click();
  };
  const chosen = (list: FileList | null) => {
    const picked = fromInput(list);
    if (target.current) client.send(target.current, picked);
    else add(picked);
    target.current = null;
  };
  const activate = (peer: PeerInfo) => {
    if (tray.length === 0) return choose(peer);
    client.send(peer, tray);
    setTray([]);
  };
  const drop = async (e: DragEvent, peer: PeerInfo | null) => {
    e.preventDefault();
    e.stopPropagation();
    dragDepth.current = 0;
    setDragging(false);
    try {
      const picked = await fromDrop(e.dataTransfer);
      if (peer) client.send(peer, picked);
      else add(picked);
    } catch {
      client.notify('Não foi possível ler esses ficheiros. Tente com o botão Escolher ficheiros.', 'error');
    }
  };
  const hasFiles = (e: DragEvent) => e.dataTransfer.types.includes('Files');

  const request = s.transfers.findLast((t) => t.direction === 'receive' && t.state === 'waiting');
  const listed = s.transfers.filter((t) => !(t.direction === 'receive' && t.state === 'waiting'));
  const traySize = tray.reduce((n, p) => n + p.file.size, 0);

  let title = isTouch ? 'Toque num dispositivo para lhe enviar ficheiros' : 'Largue os ficheiros em cima de um dispositivo';
  if (s.peers.length === 0) title = 'Abra o Nexora Drop no outro dispositivo';
  else if (tray.length > 0) title = 'Escolha quem recebe';

  return (
    <div
      className="app"
      onDragEnter={(e) => {
        if (!hasFiles(e)) return;
        dragDepth.current++;
        setDragging(true);
      }}
      onDragLeave={() => {
        dragDepth.current = Math.max(0, dragDepth.current - 1);
        if (dragDepth.current === 0) setDragging(false);
      }}
      onDragOver={(e) => hasFiles(e) && e.preventDefault()}
      onDrop={(e) => void drop(e, null)}
    >
      <Header client={client} profile={s.profile} online={s.online} />
      <main className="layout">
        <section className="field" aria-labelledby="title">
          <h1 id="title">{title}</h1>
          {s.peers.length > 0 ? (
            <ul className="devices">
              {s.peers.map((p) => (
                <Device
                  key={p.id}
                  peer={p}
                  transfer={s.transfers.find((t) => t.peer.id === p.id && ['connecting', 'waiting', 'active'].includes(t.state))}
                  trayCount={tray.length}
                  dragging={dragging}
                  onActivate={() => activate(p)}
                  onDrop={(e) => void drop(e, p)}
                />
              ))}
            </ul>
          ) : (
            <p className="empty">
              {!s.online
                ? 'A ligar ao servidor…'
                : s.profile.visible
                  ? 'Na mesma rede Wi-Fi, aparece aqui sozinho. Noutra rede, use o QR Code ou o código de ligação.'
                  : 'Está oculto na rede. Torne-se visível no topo da página, ou use o QR Code ou o código de ligação.'}
            </p>
          )}

          <div className="tray">
            {tray.length > 0 && (
              <p className="tray-summary" aria-live="polite">
                <strong>{countFiles(tray.length)}</strong> para enviar, {formatBytes(traySize)}
                <button className="text" onClick={() => setTray([])}>Limpar</button>
              </p>
            )}
            <div className="tray-actions">
              <button className="primary" onClick={() => choose(null)}>
                {tray.length > 0 ? 'Juntar ficheiros' : 'Escolher ficheiros'}
              </button>
              {canPickFolders && <button className="secondary" onClick={() => choose(null, folderInput)}>Escolher pasta</button>}
            </div>
          </div>
          <input ref={fileInput} type="file" multiple hidden onChange={(e) => chosen(e.target.files)} />
          <input ref={folderInput} type="file" hidden {...{ webkitdirectory: '' }} onChange={(e) => chosen(e.target.files)} />
        </section>

        <Connect client={client} snap={s} />
        <Transfers client={client} transfers={listed} />
      </main>
      {request && <Request key={request.key} client={client} transfer={request} />}
      <div className="notice-area" role="status">
        {s.notice && <p key={s.notice.id} className={`notice ${s.notice.tone}`}>{s.notice.text}</p>}
      </div>
    </div>
  );
}
