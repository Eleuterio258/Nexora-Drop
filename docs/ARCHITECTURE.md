# Nexora Drop — Full Core Architecture

## Product boundary

Nexora Drop transfers files between desktop and mobile devices on a local network or over the Internet. Flutter owns presentation and operating-system integration. Rust owns domain logic and transfer processing.

## Full Core responsibilities

Rust owns transfer/session state, chunk orchestration, hashing, protocol validation, crypto policy, retry policy and transport coordination.

Flutter owns UI/accessibility, file picker and save dialogs, OS permissions, QR scanning, lifecycle, platform file handles and rendering progress events. Business rules should not be duplicated in Dart.

## Platform adapters

### Native: Android, iOS, Windows, macOS, Linux
Use flutter_rust_bridge 2.x for Rust FFI. Native transport may use Rust implementations or platform libraries behind narrow adapter interfaces. Do not assume one WebRTC implementation is equally mature on every platform.

### Web
Compile the portable core to WebAssembly. Browser WebRTC, file selection and browser storage are browser APIs accessed through a Dart/JS interop adapter. WASM does not expose browser WebRTC by itself and native FFI is unavailable in browsers.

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

## MVP boundary

The initial MVP supports local file inspection/copy and BLAKE3 verification only. It does not yet implement peer discovery, WebRTC, signaling, E2E key exchange, resumable network transfer or production file permissions.
