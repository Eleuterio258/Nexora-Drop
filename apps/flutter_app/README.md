# Nexora Drop para Android e iPhone

App Flutter que troca ficheiros com a [versão web](../../docs/WEB.md) e com outros telemóveis com a app. Usa o mesmo servidor e o mesmo protocolo: ligação directa WebRTC sempre que possível, servidor intermédio cifrado quando não.

## Usar

1. Abra a [aplicação para computador](../desktop/README.md), que mostra o QR Code. Em alternativa, ligue o servidor (`npm install`, `npm run build`, `npm start`, na raiz do repositório) e abra a página que ele indica.
2. Na app, toque em **Digitalizar QR Code** e aponte ao código da página. A app guarda o endereço do servidor.
3. A partir daí, quem estiver na mesma rede aparece sozinho.

No Android, o **Nexora Drop** aparece também no menu Partilhar das outras aplicações.

| | Onde ficam os ficheiros recebidos |
|---|---|
| Android 10 ou mais recente | Transferências, pasta Nexora Drop |
| Android 7 a 9 | Pasta da aplicação; use **Partilhar** para os tirar de lá |
| iPhone e iPad | Aplicação Ficheiros, pasta Nexora Drop; **Partilhar** guarda nas Fotografias |

## Compilar

Requer Flutter 3.50 ou mais recente.

```bash
cd apps/flutter_app
flutter pub get
flutter run                     # num telemóvel ligado por USB
flutter build apk --release     # Android
flutter build ipa               # iPhone: precisa de um Mac com Xcode e conta Apple Developer
```

`--dart-define=NEXORA_SERVER=https://drop.exemplo.co.mz` inclui o endereço do servidor na app, para ninguém ter de o indicar.

**Antes de distribuir:** o APK é assinado com a chave de desenvolvimento, que muda de computador para computador. Crie uma chave própria e configure-a em `android/app/build.gradle.kts`. Sem isso, uma versão nova não se instala por cima da anterior e a Play Store recusa a app.

## Organização

- `lib/core`: protocolo, cifra e transferências. Sem ecrãs nem código nativo.
- `lib/platform`: WebRTC, ficheiros e definições.
- `lib/ui`: ecrãs.
- `android/.../MainActivity.kt`: Transferências do Android e menu Partilhar.

`lib/core` segue `apps/web/src/lib`. Uma mudança no protocolo tem de ser feita nos dois lados; `test/data/web_vectors.json` e `npm run test:interop` detectam as diferenças.

## Testes

```bash
flutter test                    # cifra, protocolo e ecrãs
npm run test:interop            # na raiz: transferências reais entre a app e um Chromium
```

## Limites conhecidos

- A app tem de estar aberta para receber: não há notificações nem transferências em segundo plano.
- No iPhone, não aparece no menu Partilhar das outras aplicações.
- Não envia pastas inteiras, mas recebe-as com a estrutura.
