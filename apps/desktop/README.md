# Nexora Drop Desktop

The desktop application is **100% Rust**. It does not use Flutter, Dart, Electron, Tauri, Node.js or a browser runtime.

- GUI: egui + eframe
- Domain and transfer core: shared Rust crates
- Native file drag-and-drop: eframe input
- File integrity: shared BLAKE3 core

## Run

From the repository root:

```bash
cargo run -p nexora_drop_desktop
```

The first desktop shell supports drag-and-drop and BLAKE3 inspection through `drop_core`. Network discovery, QR pairing, WebRTC transfer and resumable transfers are not implemented yet.

The eframe 0.38 line requires Rust 1.95 or newer. On Ubuntu, install the native build dependencies listed in the root README before compiling.
