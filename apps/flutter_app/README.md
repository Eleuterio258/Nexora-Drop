# Nexora Drop Mobile — Flutter

This Flutter application is exclusively for **Android and iOS**. Desktop is a separate native Rust application in `apps/desktop`.

Run `flutter pub get` here after creating the Android/iOS platform runners for your development machine.

Generate Rust bindings from the repository root:

```bash
flutter_rust_bridge_codegen generate
```

The UI is not yet wired to the generated Rust API. File selection, QR scanning, discovery and network transport are follow-up implementation tasks.

Do not generate Flutter Windows, macOS or Linux runners for this project.
