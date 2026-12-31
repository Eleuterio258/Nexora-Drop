# Nexora Drop — Full Core Architecture

## Product boundary

Nexora Drop transfers files between desktop and mobile devices on a local network or over the Internet. One Rust Core owns domain logic and transfer processing. Each platform has a UI and operating-system adapter appropriate to its runtime.

## Platform ownership

### Android and iOS — Flutter + Rust

- Flutter owns presentation, accessibility, OS permissions, file picker/save dialogs, camera-based QR scanning and platform lifecycle.
- Rust owns transfer/session state, chunk orchestration, hashing, protocol validation, crypto policy, retry policy and transport coordination.
- `flutter_rust_bridge` exposes the Rust API to the Flutter mobile application.
- Business rules must not be duplicated in Dart.

### Windows, Linux and macOS — 100% Rust

- Native GUI: `egui` + `eframe`.
- Domain and transfer logic: shared Rust crates linked directly into the desktop binary.
- Platform integration and filesystem access: Rust crates and narrowly scoped native adapters.
- No Flutter, Dart, Electron, Tauri, Node.js or embedded browser runtime is part of the desktop application.

### Web — TypeScript + Vite + WASM

- TypeScript owns browser UI, file picker/drop APIs, browser permissions and WebRTC browser integration.
- Portable Rust logic is compiled to WebAssembly.
- Browser WebRTC, browser file access and browser storage remain browser APIs accessed through the web adapter.
- WASM does not provide native FFI or browser APIs by itself.

## Shared Rust crates

- `drop_core`: application facade and orchestration.
- `transfer_engine`: transfer lifecycle and flow control.
- `chunk_manager`: bounded chunk streaming and integrity.
- `crypto_engine`: cryptographic operations and key lifecycle.
- `session_manager`: transfer state machine.
- `protocol`: validated wire message types.
- `discovery`: device discovery and pairing (planned).
- `transport`: transport abstraction and platform adapters (planned).

## Desktop MVP

The initial native desktop shell uses egui/eframe and links directly to `drop_core`. It supports native drag-and-drop and BLAKE3 file inspection. The GUI is Rust-only. Network delivery, discovery, QR pairing and receiving files over a network remain future implementation tasks.

## Transfer pipeline

1. Create a short-lived pairing session.
2. Authenticate the peer and exchange ephemeral key material.
3. Negotiate WebRTC DataChannel and direct connectivity using ICE/STUN.
4. Use TURN only when direct connectivity fails or policy requires it.
5. Stream bounded chunks with backpressure.
6. Persist acknowledged chunk offsets for resumability.
7. Verify chunk and final BLAKE3 digests.
8. Atomically finalize the destination where platform APIs permit.

## Security

WebRTC DataChannel uses DTLS for transport encryption. Application-layer E2E encryption can add protection when traffic is relayed through TURN, but requires authenticated key exchange and authenticated peer identity. QR codes carry only short-lived pairing references and public handshake material, never long-term credentials.

## Current MVP boundary

Implemented: local file inspection, chunked local copy, BLAKE3 integrity, native Rust desktop shell and Flutter mobile bridge API scaffold.

Not yet implemented: peer discovery, WebRTC, signaling, authenticated E2E key exchange, resumable network transfer, full receive workflow and production file permissions.
