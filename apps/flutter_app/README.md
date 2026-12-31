# Nexora Drop para Android e iPhone

App Flutter que troca ficheiros com outros telemóveis, com a [aplicação para computador](../desktop/README.md) e com qualquer navegador. Não precisa de computador, servidor nem Internet: basta uma rede Wi-Fi em comum ou o ponto de acesso de um dos telemóveis.

## Usar

1. Abra a app nos dois dispositivos, na mesma rede. Aparecem um ao outro sozinhos.
2. Toque no dispositivo e escolha os ficheiros. O outro lado aceita.
3. Se algum não aparecer, toque em **Ligar dispositivo**: um mostra o QR Code e o outro digitaliza-o.

Quem não tiver a app aponta a câmara ao mesmo QR Code: abre-se a página no navegador, servida pelo próprio telemóvel.

No Android, o **Nexora Drop** aparece também no menu Partilhar das outras aplicações.

| | Onde ficam os ficheiros recebidos |
|---|---|
| Android 10 ou mais recente | Transferências, pasta Nexora Drop |
| Android 7 a 9 | Pasta da aplicação; use **Partilhar** para os tirar de lá |
| iPhone e iPad | Aplicação Ficheiros, pasta Nexora Drop; **Partilhar** guarda nas Fotografias |

## Compilar

Requer Flutter 3.50 e Node.js 22.18 ou mais recentes. A página web vai dentro da app, por isso compila-se primeiro:

```bash
npm ci
npm run build:mobile
cd apps/flutter_app
flutter pub get
flutter run                     # num telemóvel ligado por USB
flutter build apk --release     # Android
flutter build ipa               # iPhone: precisa de um Mac com Xcode e conta Apple Developer
```

`--dart-define=NEXORA_SERVER=https://drop.exemplo.co.mz` inclui o endereço de um [servidor](../../docs/WEB.md), para trocar ficheiros também entre redes diferentes, pela Internet.

**Antes de distribuir:** o APK é assinado com a chave de desenvolvimento, que muda de computador para computador. Crie uma chave própria e configure-a em `android/app/build.gradle.kts`. Sem isso, uma versão nova não se instala por cima da anterior e a Play Store recusa a app.

## Organização

- `lib/core`: protocolo, cifra e transferências. Sem ecrãs nem código nativo. `hub.dart` é o ponto de encontro que cada app oferece às outras; `discovery.dart` encontra-as na rede.
- `lib/platform`: WebRTC, ficheiros e definições.
- `lib/ui`: ecrãs.
- `android/.../MainActivity.kt`: Transferências do Android e menu Partilhar.

`lib/core` segue `apps/web/src/lib`. Uma mudança no protocolo tem de ser feita nos dois lados; `test/data/web_vectors.json` e `npm run test:interop` detectam as diferenças.

## Testes

```bash
flutter test                    # cifra, protocolo e ecrãs
# na raiz: transferências reais com um Chromium e com o computador em Rust
cargo build --example echo -p web_host
npm run test:interop
```

## Limites conhecidos

- A app tem de estar aberta para receber: não há notificações nem transferências em segundo plano.
- No iPhone, a Apple só permite a descoberta automática com uma autorização que tem de lhe ser pedida (`com.apple.developer.networking.multicast`). Sem ela, use o QR Code.
- Algumas redes públicas, como as de hotéis, impedem os dispositivos de falar entre si. Use o ponto de acesso de um dos telemóveis.
- No iPhone, não aparece no menu Partilhar das outras aplicações.
- Não envia pastas inteiras, mas recebe-as com a estrutura.
