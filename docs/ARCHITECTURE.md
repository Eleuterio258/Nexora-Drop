# Nexora Drop — Full Core Architecture

## Product boundary

Nexora Drop transfers files between desktop and mobile devices on a local network or over the Internet. One Rust Core owns domain logic and transfer processing. Each platform has a UI and an operating-system adapter appropriate to its runtime.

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
- Current state: protocol and encryption are implemented in TypeScript, using the same ChaCha20-Poly1305 and BLAKE3 algorithms as the core. See [WEB.md](WEB.md).
- Planned: portable Rust logic compiled to WebAssembly.
- Browser WebRTC, browser file access and browser storage remain browser APIs accessed through the web adapter.
- WASM does not provide native FFI or browser APIs by itself.

## Shared Rust crates

- `drop_core`: application facade and orchestration.
- `transfer_engine`: local transfer lifecycle and flow control.
- `tcp_transport`: encrypted TCP file transfer for trusted LANs.
- `chunk_manager`: bounded chunk streaming and integrity.
- `crypto_engine`: pairing-code key derivation, offer authentication and ChaCha20-Poly1305 chunk encryption.
- `session_manager`: transfer state machine.
- `protocol`: validated wire message types.
- `discovery`: device discovery and pairing (planned).

## LAN transport protocol

1. Receiver binds a TCP socket on the configured LAN port and generates a random UUIDv4 pairing code (128 bits).
2. Sender connects using the receiver's LAN address and pairing code.
3. Sender sends a bounded JSON offer containing transfer ID, safe filename, size, chunk size and BLAKE3 digest. The offer is authenticated with a per-transfer key derived from the pairing code and random transfer ID.
4. Receiver verifies the offer authentication before presenting it to the user.
5. Receiver explicitly accepts or rejects the offer. Approval expires after a bounded timeout.
6. Sender streams fixed-size chunks encrypted with ChaCha20-Poly1305. Chunk indices are included in the nonce and authenticated data; each transfer has its own derived key.
7. Receiver decrypts into a temporary file, calculates BLAKE3 and compares it with the offered digest.
8. Only after successful verification does the receiver create a collision-safe final filename and move the data into place.

The LAN transport bounds offer size, file size, approval time and idle transfer time. It handles one receiver connection at a time in this MVP. File names are validated to prevent path traversal and platform-reserved names.

## Security boundary

- The pairing code is a temporary 128-bit random credential and must be shared out of band. The UI currently displays it as text; QR pairing will replace manual entry.
- The offer is authenticated, and file payload blocks are encrypted/authenticated with ChaCha20-Poly1305.
- The pairing code is never sent over the TCP connection.
- File metadata in the offer is not encrypted in the current LAN protocol.
- The current transport is intended for trusted private LANs, not direct public Internet exposure. Production deployment needs connection quotas, rate limits, replay/session policy, improved UX for code rotation, security review and denial-of-service protections.
- Internet transfers will use a separate WebRTC DataChannel path, which has DTLS transport encryption and requires signaling plus ICE/STUN/TURN. Application-layer E2E protection may remain useful when relays are involved.

## Desktop MVP

The native desktop shell uses egui/eframe and links directly to `drop_core` and `tcp_transport`. It supports native drag-and-drop, BLAKE3 inspection, TCP sending, a listening receiver, temporary pairing code, explicit offer approval, encrypted chunk transfer and progress display.

## Current limitations

Not yet implemented in the native applications: automatic LAN discovery, QR pairing, cross-Internet transfer, resume after interruption, multi-peer concurrency, mobile-to-desktop integration and production packaging. The web application covers discovery, QR pairing and Internet transfer between browsers only.
