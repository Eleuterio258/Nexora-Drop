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
- [ ] Add native file picker and save destination UX

## MVP 2 — pairing and signaling
- [ ] Short-lived pairing tokens and QR flow
- [ ] WebSocket signaling service
- [ ] Peer authentication and replay protection
- [ ] LAN discovery

## MVP 3 — peer-to-peer transfer
- [ ] WebRTC DataChannel adapter
- [ ] ICE/STUN/TURN configuration
- [ ] Backpressure and progress events
- [ ] Chunk acknowledgements and resume
- [ ] Receive approval and safe destination handling

## MVP 4 — web target
- [ ] TypeScript + Vite PWA
- [ ] WASM-compatible core subset
- [ ] Browser WebRTC adapter
- [ ] Browser file APIs and storage constraints

## MVP 5 — production hardening
- [ ] Authenticated E2E key exchange
- [ ] Fuzzing and protocol limits
- [ ] Large-file and interruption tests
- [ ] Windows, Linux, macOS, Android and iOS release pipelines
- [ ] Cross-platform security review
