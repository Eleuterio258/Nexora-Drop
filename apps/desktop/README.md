# Nexora Drop para computador

Aplicação **100% Rust** (egui e eframe). Um único executável: não precisa de Node.js, navegador nem instalação.

## Usar

1. Abra o executável. No Windows, autorize o acesso a **redes privadas** quando a firewall perguntar.
2. Outros computadores com o Nexora Drop e telemóveis com a [app](../flutter_app/README.md) aparecem sozinhos. Sem a app, aponte a câmara do telemóvel ao QR Code.
3. Largue ficheiros ou pastas na janela e clique no dispositivo. Para receber, clique em **Aceitar**.

Os ficheiros recebidos ficam em Transferências, na pasta Nexora Drop. Pode escolher outra na própria janela.

## Como funciona

O executável serve a página web na porta 8787 (ou numa das nove seguintes, se estiver ocupada) e entra na rede como mais um dispositivo, com o [protocolo da versão web](../../docs/WEB.md):

- `crates/web_protocol`: troca de chaves, cifra e mensagens. É a implementação em Rust do protocolo web.
- `crates/web_host`: servidor, encontro entre dispositivos e motor de transferências. Não depende da interface.
- `apps/desktop/src/devices.rs`: a janela.

Os dados passam directamente entre o telemóvel e este computador, cifrados de ponta a ponta. O servidor só aceita endereços da rede local.

Cada executável anuncia-se na rede (UDP, porta 48787). Quando dois se encontram, um liga-se ao servidor do outro e entra nele como dispositivo (`crates/web_host/src/remote.rs`).

As páginas **Envio directo por IP** usam o protocolo TCP anterior (`crates/tcp_transport`) e continuam disponíveis.

## Compilar

Requer Rust 1.95 e Node.js 22.18 ou mais recentes. A página web tem de ser compilada primeiro, porque vai dentro do executável:

```bash
npm ci
npm run build
cargo build --release -p nexora_drop_desktop
```

O resultado fica em `target/release`. O workflow **Desktop executables**, no separador Actions, compila para Windows, macOS e Linux.

Para criar o `.exe` a partir de Linux:

```bash
sudo apt-get install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p nexora_drop_desktop
```

## Testes

```bash
cargo test --workspace
cargo build --example echo -p web_host
npm run test:desktop       # transferências reais entre o motor em Rust e um Chromium
```

`NEXORA_SERVER_BIN=target/debug/examples/echo` corre também os testes da web (`test:e2e`) e da app (`test:interop`) contra o servidor em Rust.

## Limites conhecidos

- O executável não está assinado: o Windows mostra um aviso do SmartScreen na primeira vez.
- Se um computador não aparecer noutro, escreva o endereço dele no campo do código. Acontece quando a rede ou a firewall bloqueiam os anúncios.
- Só funciona na rede local. Pela Internet, use o servidor descrito em `docs/WEB.md`.
