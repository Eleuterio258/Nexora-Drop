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
| Web | TypeScript + Vite PWA | Portable Rust compiled to WASM |

Desktop is a native Rust application. It does not embed Flutter, Dart, Electron, Tauri, Node.js or a browser runtime.

The Web target uses browser APIs for file access and WebRTC. WASM supplies portable Rust logic; it does not replace browser APIs or enable native FFI in a browser.

## Workspace

```text
apps/
  desktop/                 Native Rust desktop application (egui + eframe)
  flutter_app/              Flutter mobile application (Android/iOS only)
  web/                      TypeScript + Vite PWA (planned)
crates/
  drop_core/                Application facade and CLI
  transfer_engine/          Transfer orchestration
  chunk_manager/            Chunking and BLAKE3 integrity
  crypto_engine/            Cryptographic primitives
  session_manager/          Transfer session state
  protocol/                 Wire protocol types
packages/
  nexora_bridge/            flutter_rust_bridge API for mobile
server/
  signaling/                WebSocket signaling service (planned)
  turn/                     TURN deployment configuration (planned)
docs/                       Technical documentation
```

## Current implementation

- Native Rust desktop shell with egui/eframe.
- Desktop drag-and-drop file intake.
- Shared Rust Core file inspection and BLAKE3 integrity calculation.
- Rust CLI for local inspection and chunked local copy.
- flutter_rust_bridge API surface and Flutter mobile UI scaffold.

The current desktop MVP is a native shell and local file-integrity workflow. It does **not** yet provide network peer discovery, QR pairing, WebRTC transfer, resumable transfers or production-grade receive permissions.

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

Drag files into the Send screen, then select **Verificar BLAKE3** to run the shared Rust Core against the file.

## Build and test Rust

```bash
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo run -p drop_core --bin nexora-drop -- inspect ./example.bin
cargo run -p drop_core --bin nexora-drop -- copy ./example.bin ./received.bin
```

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

## Security and networking roadmap

- WebRTC DataChannel provides DTLS transport encryption.
- Application-layer E2E encryption requires authenticated key exchange and peer identity.
- QR pairing payloads must be short-lived and must not contain long-term secrets.
- TURN relays traffic and can incur bandwidth costs.
- Resume, backpressure, destination permissions, safe filename handling and interruption recovery are required before production.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md).
