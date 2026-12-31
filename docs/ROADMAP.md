# Roadmap

## MVP 1 — local Rust core
- [x] Cargo workspace and crate boundaries
- [x] File inspection and BLAKE3 digest
- [x] Bounded chunked local copy
- [x] Flutter UI scaffold
- [x] flutter_rust_bridge API surface
- [ ] Generate and compile bindings in CI
- [ ] Wire generated API into Flutter UI

## MVP 2 — pairing and signaling
- [ ] Short-lived pairing tokens and QR flow
- [ ] WebSocket signaling service
- [ ] Peer authentication and replay protection

## MVP 3 — peer-to-peer transfer
- [ ] WebRTC DataChannel adapter
- [ ] ICE/STUN/TURN configuration
- [ ] Backpressure and progress events
- [ ] Chunk acknowledgements and resume

## MVP 4 — web target
- [ ] WASM-compatible core subset
- [ ] Browser WebRTC adapter
- [ ] Browser file APIs and storage constraints

## MVP 5 — production hardening
- [ ] Authenticated E2E key exchange
- [ ] Fuzzing and protocol limits
- [ ] Large-file and interruption tests
- [ ] Cross-platform security review
