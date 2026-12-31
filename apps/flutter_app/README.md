# Flutter application

This directory contains the initial Nexora Drop Flutter UI scaffold.

Run `flutter pub get` here after creating the platform runners required by your development machine. The Android/iOS/desktop runner folders are not yet committed.

Generate the Rust bindings from the repository root:

```bash
flutter_rust_bridge_codegen generate
```

The UI is not wired to the generated Rust API yet. File selection, QR scanning, device discovery and network transport are follow-up implementation tasks.
