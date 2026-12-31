# Nexora Drop Roadmap

## MVP 1 — shared Rust core and platform foundations
- [x] Cargo workspace and crate boundaries
- [x] File inspection and BLAKE3 digest
- [x] Bounded chunked local copy
- [x] flutter_rust_bridge API surface for mobile
- [x] Flutter mobile UI scaffold
- [x] Native Rust desktop app using egui/eframe
- [x] Desktop drag-and-drop file intake
- [x] Desktop BLAKE3 inspection through shared Rust Core
- [ ] Generate and compile mobile bindings in CI
- [ ] Wire generated Rust API into Flutter mobile UI

## MVP 2 — secure LAN transfer
- [x] TCP receiver and sender
- [x] Temporary 128-bit pairing code
- [x] Authenticated file offer
- [x] Explicit receiver approval and timeout
- [x] Per-chunk ChaCha20-Poly1305 encryption
- [x] BLAKE3 validation before finalizing
- [x] Collision-safe destination naming
- [x] Desktop send/receive screens and transfer progress
- [ ] Automatic LAN device discovery
- [ ] QR pairing instead of manual address/code entry
- [ ] Cancel transfer and receiver shutdown handling
- [ ] Integration tests for wrong pairing code, rejected offers and interrupted transfers

## MVP 3 — cross-Internet peer-to-peer
- [x] WebRTC DataChannel adapter (web)
- [x] WebSocket signaling service
- [x] ICE/STUN/TURN configuration
- [ ] Authenticated peer session and replay protection
- [ ] Backpressure and transfer resume
- [ ] Multi-peer concurrency and rate limits

## MVP 4 — mobile and web clients
- [ ] Generate and compile Flutter Rust bindings
- [x] Web/mobile protocol in a Rust crate, used by the desktop application
- [ ] Use that crate in the mobile and web applications through bindings and WASM
- [x] Flutter mobile file picker and destination permissions
- [x] QR scanning and mobile receiver approval
- [x] Transfers between the mobile and web applications
- [ ] Background transfers and notifications on mobile
- [x] React + TypeScript + Vite web application
- [ ] WASM-compatible core subset
- [x] Browser WebRTC adapter and browser file APIs
- [x] Interoperability between the web/mobile protocol and the desktop application

## MVP 5 — production hardening
- [ ] Fuzzing and protocol limits
- [ ] Large-file and interruption tests
- [ ] Windows, Linux, macOS, Android and iOS release pipelines
- [ ] Security review and threat model
- [ ] Signed installers and release automation
