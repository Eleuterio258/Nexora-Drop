# Nexora Drop

Cross-platform file transfer application inspired by AirDrop, built with **Flutter + Rust**.

## Architecture

- **Flutter**: presentation, platform permissions, file selection and OS integration.
- **Rust Full Core**: transfer orchestration, chunking, hashing, sessions, protocol and security.
- **Native bridge**: `flutter_rust_bridge` for mobile and desktop.
- **Web target**: Rust compiled to WebAssembly; browser-owned WebRTC APIs are accessed through a web adapter. Native FFI is not available in browsers.
- **Networking roadmap**: WebRTC DataChannel, WebSocket signaling and STUN/TURN infrastructure.

## Workspace

```text
apps/flutter_app/        Flutter application
crates/drop_core/        Application facade and CLI
crates/transfer_engine/  Transfer orchestration
crates/chunk_manager/    Chunking and BLAKE3 integrity
crates/crypto_engine/    Cryptographic primitives
crates/session_manager/  Transfer session state
crates/protocol/         Wire protocol types
packages/nexora_bridge/  flutter_rust_bridge API
server/signaling/        Signaling service (planned)
docs/                    Technical documentation
```

## Current MVP

The initial Rust MVP inspects a file and copies it in bounded chunks while calculating BLAKE3 hashes. It is a local integrity-test harness, not yet a network transfer implementation.

## Requirements

- Rust stable toolchain and Cargo
- Flutter stable SDK
- Dart SDK provided by Flutter
- flutter_rust_bridge_codegen 2.x

## Build and test Rust

```bash
cargo check --workspace
cargo test --workspace
cargo run -p drop_core --bin nexora-drop -- inspect ./example.bin
cargo run -p drop_core --bin nexora-drop -- copy ./example.bin ./received.bin
```

## Generate Flutter bindings

From the repository root:

```bash
cargo install flutter_rust_bridge_codegen --version 2.11.1 --locked
flutter_rust_bridge_codegen generate
cd apps/flutter_app
flutter pub get
flutter run
```

The Flutter application is a scaffold. The generated bridge must be wired into the UI before the Flutter app can invoke the Rust API.

## Security notes

- WebRTC already encrypts transport with DTLS; application-layer E2E encryption is a separate planned layer.
- QR pairing payloads must be short-lived and must not contain long-term secrets.
- TURN relays traffic and can incur bandwidth costs.
- Key exchange must be authenticated; do not deploy unauthenticated ephemeral keys.
- Resume, backpressure, destination permissions and safe filename handling are required before production.

## Status

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md).
