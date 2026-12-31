# Nexora Drop Web

Transferência de ficheiros entre computadores, telemóveis e tablets, só com o navegador.
Interface em `apps/web` (React, TypeScript, Vite); servidor em `server/signaling` (Node.js, TypeScript).

## Começar

Requer Node.js 22.18 ou mais recente.

```bash
npm install
npm run build
npm start          # http://localhost:8787
```

O terminal mostra também o endereço para os outros dispositivos da rede (por exemplo `http://192.168.1.20:8787`). Se não abrir, autorize a porta 8787 na firewall do computador.

Para desenvolver, `npm run dev` abre a interface em `http://localhost:5173`, com actualização automática.

## Como funciona

1. **Descoberta.** O servidor agrupa os dispositivos pelo endereço de rede. Quem estiver noutra rede liga-se por QR Code ou por um código de 6 dígitos, que expira em 5 minutos e serve uma única vez.
2. **Chaves.** Os dois navegadores fazem uma troca X25519 com compromisso prévio e derivam uma chave por sentido. Os dois ecrãs mostram quatro palavras; se forem iguais, ninguém está no meio, nem o próprio servidor.
3. **Transporte.** Tenta-se um canal WebRTC directo. Se não abrir em 8 segundos, os mesmos blocos passam pelo servidor.
4. **Autorização.** Nada é enviado antes de quem recebe aceitar.
5. **Conteúdo.** Blocos de 64 KiB com ChaCha20-Poly1305 nos dois caminhos, nomes dos ficheiros incluídos. No fim, cada ficheiro é confirmado com BLAKE3. No máximo 8 MB ficam por confirmar.

O servidor intermédio **não guarda ficheiros**: reencaminha blocos que não consegue decifrar, só em memória.

## HTTP e HTTPS

| | `http://192.168…` | HTTPS |
|---|---|---|
| Enviar, receber, cifra, ligação directa | sim | sim |
| Ler o QR com a aplicação Câmara do telemóvel | sim | sim |
| Digitalizar o QR dentro da página | não | sim |
| Gravar directamente numa pasta (Chrome e Edge) | não | sim |
| Folha de partilha do telemóvel e ecrã sempre ligado | não | sim |

Em HTTP, alguém que controle a rede pode alterar a própria página. Na Internet use sempre HTTPS.

## Publicar na Internet

Ponha o servidor atrás de um proxy com HTTPS (Caddy, Nginx) que aceite WebSocket em `/ws` e conserve o cabeçalho `Host`:

```bash
docker build -t nexora-drop .
docker run -p 127.0.0.1:8787:8787 -e TRUST_PROXY_HOPS=1 -e PUBLIC_URL=https://drop.exemplo.co.mz nexora-drop
```

`TRUST_PROXY_HOPS` é indispensável atrás de um proxy. Sem ele, a descoberta na rede fica desligada, para não mostrar desconhecidos uns aos outros.

| Variável | Valor inicial | Para que serve |
|---|---|---|
| `PORT`, `HOST` | `8787`, `0.0.0.0` | Onde o servidor escuta |
| `PUBLIC_URL` | endereço da rede local | Endereço usado no QR Code |
| `TRUST_PROXY_HOPS` | `0` | Quantos proxies seus existem à frente |
| `ALLOWED_ORIGINS` | vazio | Outras origens que podem usar o servidor |
| `STUN_URLS` | STUN público da Google | Vazio para funcionar só na rede local |
| `TURN_URLS`, `TURN_SECRET` | vazio | coturn com `use-auth-secret` |
| `RELAY_MAX_MB` | `2048` | Limite por par de dispositivos e ligação; `0` desliga o servidor intermédio |
| `MAX_CONNECTIONS_PER_IP` | `100` | Ligações simultâneas por IP |
| `CODE_TTL_SECONDS` | `300` | Validade do código |
| `TLS_CERT`, `TLS_KEY` | vazio | HTTPS sem proxy |

O estado vive em memória: use uma única instância.

## Limites conhecidos

- A versão web comunica com a [app móvel](../apps/flutter_app/README.md) e com a [aplicação para computador](../apps/desktop/README.md), que traz esta página incluída.
- Uma transferência interrompida recomeça no ficheiro em que parou, não a meio dele.
- Sem gravação em pasta, o ficheiro fica no navegador até ser guardado. Acima de 1 GB, a página avisa.
- Os telemóveis suspendem páginas em segundo plano: mantenha o ecrã na página durante a transferência.
- Em redes móveis, vários clientes podem partilhar o mesmo IP público e ver os nomes uns dos outros. O interruptor **Visível na rede** evita-o; nunca se recebe nada sem aceitar.
- O navegador pode ligar-se por IPv4 num dispositivo e IPv6 noutro. Nesse caso não se descobrem sozinhos; use o QR Code.

## Testes

```bash
npm test                                  # servidor, cifra e protocolo
npm run build && npm run test:e2e         # transferências reais entre dois Chromium
```

Para os testes no navegador, instale-o uma vez com `npx playwright install chromium`, ou indique outro com `CHROME_PATH`.
