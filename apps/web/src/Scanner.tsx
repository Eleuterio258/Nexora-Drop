import { useEffect, useRef, useState } from 'react';

export function Scanner({ onCode, onClose }: { onCode(code: string): void; onClose(): void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const deliver = useRef(onCode);
  deliver.current = onCode;
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    dialog.current!.showModal();
    let stopped = false;
    let stream: MediaStream | undefined;
    let timer: ReturnType<typeof setTimeout>;

    const run = async () => {
      if (!navigator.mediaDevices) {
        setProblem('O navegador só deixa usar a câmara em páginas HTTPS. Abra a aplicação Câmara do telemóvel e aponte-a ao QR Code, ou escreva o código.');
        return;
      }
      try {
        const [media, { default: decodeQR }] = await Promise.all([
          navigator.mediaDevices.getUserMedia({ video: { facingMode: 'environment' }, audio: false }),
          import('qr/decode.js'),
        ]);
        stream = media;
        if (stopped) return media.getTracks().forEach((t) => t.stop());
        const v = video.current!;
        v.srcObject = media;
        await v.play();
        const canvas = document.createElement('canvas');
        const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
        const scan = () => {
          if (stopped) return;
          const scale = Math.min(1, 720 / Math.max(v.videoWidth, v.videoHeight, 1));
          canvas.width = Math.round(v.videoWidth * scale);
          canvas.height = Math.round(v.videoHeight * scale);
          if (canvas.width > 0) {
            ctx.drawImage(v, 0, 0, canvas.width, canvas.height);
            try {
              const text = decodeQR(ctx.getImageData(0, 0, canvas.width, canvas.height));
              const code = /#c=(\d{6})$/.exec(text)?.[1];
              if (code) return deliver.current(code);
              setProblem('Esse QR Code não é do Nexora Drop.');
            } catch { /* nenhum QR nesta imagem */ }
          }
          timer = setTimeout(scan, 150);
        };
        scan();
      } catch (e) {
        if (stopped) return;
        const denied = e instanceof DOMException && e.name === 'NotAllowedError';
        setProblem(denied ? 'A câmara está bloqueada. Autorize-a nas definições do navegador, ou escreva o código.' : 'Não foi possível abrir a câmara. Escreva o código.');
      }
    };
    void run();
    return () => {
      stopped = true;
      clearTimeout(timer);
      stream?.getTracks().forEach((t) => t.stop());
    };
  }, []);

  return (
    <dialog ref={dialog} className="scanner" onClose={onClose} aria-labelledby="scan-title">
      <h2 id="scan-title">Aponte ao QR Code do outro dispositivo</h2>
      <video ref={video} playsInline muted />
      {problem && <p role="alert">{problem}</p>}
      <button className="secondary" onClick={() => dialog.current!.close()}>Fechar</button>
    </dialog>
  );
}
