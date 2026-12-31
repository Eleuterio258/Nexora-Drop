/** Mensagens trocadas entre o navegador e o servidor de sinalização. */
export type DeviceKind = 'phone' | 'tablet' | 'computer';

export interface PeerInfo {
  /** 32 caracteres hexadecimais, estável enquanto o separador existir. */
  id: string;
  name: string;
  kind: DeviceKind;
  os: string;
  /** Muda sempre que o dispositivo volta a ligar-se ao servidor. */
  epoch: number;
}

export interface IceServer {
  urls: string[];
  username?: string;
  credential?: string;
}

export type ClientMessage =
  | { t: 'hello'; token: string; name: string; kind: DeviceKind; os: string; visible: boolean }
  | { t: 'update'; name: string; visible: boolean }
  | { t: 'code-create' }
  | { t: 'code-join'; code: string }
  | { t: 'signal'; to: string; data: unknown };

export type ServerError = 'code-invalid' | 'code-own' | 'rate-limited' | 'relay-limit' | 'peer-unavailable';

export type ServerMessage =
  | {
      t: 'welcome';
      id: string;
      iceServers: IceServer[];
      /** 0 = servidor intermédio desactivado. */
      relayMaxBytes: number;
      /** Endereço que outros dispositivos conseguem abrir, quando é conhecido. */
      shareOrigin: string | null;
    }
  | { t: 'peers'; peers: PeerInfo[] }
  | { t: 'code'; code: string; ttlMs: number }
  | { t: 'paired'; peer: PeerInfo }
  | { t: 'signal'; from: string; data: unknown }
  | { t: 'error'; error: ServerError; peer?: string };

/** Quadros binários do servidor intermédio: 16 bytes de identificador + conteúdo cifrado. */
export const RELAY_ID_BYTES = 16;
/** O identificador foi assumido por outra ligação com o mesmo token. */
export const CLOSE_REPLACED = 4001;
