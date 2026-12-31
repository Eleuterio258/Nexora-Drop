# Nexora Drop

Cross-platform file transfer application inspired by AirDrop, with a shared **Rust Full Core**.

## Platform architecture

| Target | UI | Core |
|---|---|---|
| Android | Flutter | Rust via flutter_rust_bridge |
| iOS | Flutter | Rust via flutter_rust_bridge |
| Windows | **100% Rust + egui/eframe** | Rust, linked directly |
| Linux | **100% Rust + egui/eframe** | Rust, linked directly |
| macOS | **100% Rust + egui/eframe** | Rust, linked directly |
| Web | React + TypeScript + Vite | TypeScript implementation (X25519, ChaCha20-Poly1305, BLAKE3) |

Desktop is a native Rust application. It does not embed Flutter, Dart, Electron, Tauri, Node.js or a browser runtime.

The Web target uses browser APIs for file access and WebRTC, with a small Node.js signaling server. It does not use the Rust crates yet and does not interoperate with the desktop TCP protocol.

## Run the web application

```bash
npm install
npm run build
npm start        # http://localhost:8787
```

See [docs/WEB.md](docs/WEB.md) (Portuguese) for configuration, deployment, security and limits.

## Workspace

```text
apps/
  desktop/                 Native Rust desktop application (egui + eframe)
  flutter_app/              Flutter mobile application (Android/iOS only)
  web/                      React + TypeScript + Vite web application
crates/
  drop_core/                Application facade and CLI
  transfer_engine/          Local transfer orchestration
  tcp_transport/            Encrypted LAN transport over TCP
  chunk_manager/            Chunking and BLAKE3 integrity
  crypto_engine/            Pairing key derivation and ChaCha20-Poly1305
  session_manager/          Transfer session state
  protocol/                 Wire protocol types
packages/
  nexora_bridge/            flutter_rust_bridge API for mobile
server/
  signaling/                Signaling and encrypted relay service (Node.js)
  turn/                     TURN deployment configuration (planned)
docs/                       Technical documentation
```

## Current implementation

- Native Rust desktop shell with egui/eframe.
- Desktop drag-and-drop file intake and file queue.
- Rust Core file inspection and BLAKE3 integrity calculation.
- **Encrypted LAN file transfer over TCP**, with temporary pairing code and explicit receiver approval.
- Per-transfer key derivation and ChaCha20-Poly1305 authenticated encryption for each chunk.
- Receiver-side BLAKE3 verification and collision-safe destination naming.
- Rust CLI for local inspection and chunked local copy.
- flutter_rust_bridge API surface and Flutter mobile UI scaffold.

The LAN transport is an initial implementation for trusted local networks. It requires the sender to enter the receiver's IP address, TCP port and temporary pairing code. It does not yet provide automatic device discovery, QR pairing, Internet relay, transfer resume or a production-ready release pipeline.

## Requirements

- Rust stable **1.95 or newer**
- Flutter stable SDK for Android/iOS mobile development
- flutter_rust_bridge_codegen 2.x for mobile bindings

On Ubuntu, install desktop build dependencies:

```bash
sudo apt-get update
sudo apt-get install -y pkg-config libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-dev libwayland-dev libssl-dev
```

## Run the native desktop application

From the repository root:

```bash
cargo run -p nexora_drop_desktop
```

### LAN transfer walkthrough

1. On the receiving computer, open **Receber** and activate the receiver.
2. Share the receiver's LAN IP address and displayed temporary pairing code with the sender.
3. On the sender, drag files into **Enviar**, enter the receiver address (for example, `192.168.1.20:45454`) and the pairing code.
4. The receiver reviews the file offer and explicitly accepts or rejects it.
5. Follow the progress under **Transferências**. The receiver verifies BLAKE3 before finalizing the file.

Allow TCP port 45454 (or the configured port) through the receiving computer's firewall. Both computers must be able to reach each other over the local network. Do not expose this development listener directly to the public Internet.

## Build and test Rust

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo run -p nexora_drop_desktop
cargo run -p drop_core --bin nexora-drop -- inspect ./example.bin
cargo run -p drop_core --bin nexora-drop -- copy ./example.bin ./received.bin
```

## Download Android APK and publish a GitHub Release

The **Android APK** workflow builds the release APK when relevant changes are pushed to `main`. It also supports manual builds and can publish the APK in **Releases**.

### Build an APK only

1. Open the repository's **Actions** tab.
2. Select **Android APK** and click **Run workflow**.
3. Leave **Release version** empty and start the workflow.
4. Open the completed run and download the `nexora-drop-android-apk-...` artifact from **Artifacts**.
5. Extract the ZIP; it contains `app-release.apk`.

### Publish the APK under Releases

1. Open **Actions → Android APK → Run workflow**.
2. Enter a version tag under **Release version**, for example `v0.1.0-alpha.1`.
3. Click **Run workflow**. The workflow builds the APK and publishes a GitHub pre-release with `app-release.apk` attached.
4. Open the repository's **Releases** page to download the APK directly.

Pushing a version tag beginning with `v` (for example `v0.1.0-alpha.1`) also triggers the build and publishes the APK as a pre-release automatically.

The workflow generates the Android project files in its temporary CI workspace because the Android runner is not yet committed to this repository. The APK is the current Flutter mobile UI scaffold: file picking, QR pairing and transfer operations are not yet connected to the Rust Core, so it is not yet a feature-complete mobile client. GitHub Actions artifacts are retained for 30 days; published Releases remain available until removed.

## Generate Flutter Mobile bindings

From the repository root:

```bash
cargo install flutter_rust_bridge_codegen --version 2.11.1 --locked
flutter_rust_bridge_codegen generate
cd apps/flutter_app
flutter pub get
flutter run
```

The Flutter application is for Android and iOS. Do not create or use Flutter Windows, macOS or Linux runners for Nexora Drop Desktop.

## Security and networking notes

- LAN file contents are encrypted per chunk with ChaCha20-Poly1305. The transfer key is derived from a random 128-bit UUID pairing code and a unique transfer ID.
- The offer is authenticated before the receiver displays it. The receiver must explicitly approve the offer.
- BLAKE3 validates the completed file before it is saved under its final name.
- Pairing codes are temporary session credentials. Do not reuse them outside the current trusted LAN session.
- File metadata in the initial offer is visible on the LAN; file payload chunks are encrypted.
- This TCP MVP is intended for trusted local networks. Internet transfer will use a separately designed WebRTC/DTLS path with signaling and STUN/TURN.
- Resume, backpressure, connection quotas, rate limiting, automated discovery, QR pairing and security review are still required before production.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md).
