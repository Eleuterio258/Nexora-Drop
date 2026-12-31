import type { DropClient, Transfer } from './lib/client.ts';
import { canShare, countFiles, download, downloadAll, formatBytes, share } from './lib/files.ts';

function pace(t: Transfer): string {
  if (t.speed <= 0) return '';
  const s = Math.ceil((t.total - t.bytes) / t.speed);
  return `, ${formatBytes(t.speed)}/s, ${s < 60 ? `faltam ${s} s` : `faltam ${Math.ceil(s / 60)} min`}`;
}

function status(t: Transfer): string {
  switch (t.state) {
    case 'connecting': return 'A ligar…';
    case 'waiting': return `À espera que ${t.peer.name} aceite`;
    case 'active': return `${formatBytes(t.bytes)} de ${formatBytes(t.total)}${pace(t)}`;
    case 'done': return t.direction === 'send' ? `Entregue, ${formatBytes(t.total)}` : `${t.toFolder ? 'Guardado na pasta' : 'Recebido'}, ${formatBytes(t.total)}`;
    case 'rejected': return `${t.peer.name} recusou`;
    case 'cancelled': return 'Cancelado';
    case 'failed': return t.error ?? 'Não foi concluído';
  }
}

export function Transfers({ client, transfers }: { client: DropClient; transfers: Transfer[] }) {
  if (transfers.length === 0) return null;
  return (
    <section className="transfers" aria-labelledby="transfers-title">
      <h2 id="transfers-title">Transferências</h2>
      <ul>
        {transfers.map((t) => <Row key={t.key} client={client} t={t} />)}
      </ul>
    </section>
  );
}

function Row({ client, t }: { client: DropClient; t: Transfer }) {
  const running = t.state === 'connecting' || t.state === 'waiting' || t.state === 'active';
  const received = t.files.flatMap((f) => (f.blob ? [{ path: f.path, blob: f.blob }] : []));
  const one = t.files.length === 1;
  const what = one ? t.files[0]!.path.split('/').pop() : countFiles(t.files.length);
  const attempt = (work: Promise<void>) => work.catch(() => client.notify('Não foi possível guardar. Tente ficheiro a ficheiro.', 'error'));

  return (
    <li className={`transfer ${t.state}`}>
      <div className="transfer-main">
        <p className="transfer-title">
          <span className="path">{what}</span> <span className="direction">{t.direction === 'send' ? 'para' : 'de'} {t.peer.name}</span>
        </p>
        <p className="transfer-status">{status(t)}</p>
        {running && (
          <>
            <progress max={Math.max(1, t.total)} value={t.state === 'active' ? t.bytes : 0} aria-label={`Progresso de ${what}`} />
            {t.words.length > 0 && (
              <p className="verify">
                {t.transport === 'relay' ? 'Pelo servidor, cifrado. ' : 'Ligação directa, cifrada. '}
                Palavras de segurança: <strong>{t.words.join(', ')}</strong>
              </p>
            )}
          </>
        )}
        {received.length > 1 && (
          <details>
            <summary>Ver ficheiros</summary>
            <ul className="received">
              {received.slice(0, 200).map((f) => (
                <li key={f.path}>
                  <span className="path">{f.path}</span>
                  <button className="text" aria-label={`Guardar ${f.path}`} onClick={() => download(f.blob, f.path.split('/').pop()!)}>Guardar</button>
                </li>
              ))}
              {received.length > 200 && <li>Os restantes estão em Guardar tudo.</li>}
            </ul>
          </details>
        )}
      </div>
      <div className="transfer-actions">
        {running && <button className="secondary" onClick={() => client.cancel(t.key)}>Cancelar</button>}
        {!running && canShare(received) && <button className="primary" onClick={() => void attempt(share(received))}>Partilhar</button>}
        {!running && received.length === 1 && <button className="secondary" onClick={() => download(received[0]!.blob, received[0]!.path.split('/').pop()!)}>Guardar</button>}
        {!running && received.length > 1 && <button className="secondary" onClick={() => void attempt(downloadAll(received))}>Guardar tudo (.zip)</button>}
        {t.direction === 'send' && (t.state === 'failed' || t.state === 'cancelled' || t.state === 'rejected') && (
          <button className="secondary" onClick={() => client.retry(t.key)}>Enviar de novo</button>
        )}
        {!running && <button className="text" onClick={() => client.dismiss(t.key)}>Remover</button>}
      </div>
    </li>
  );
}
