import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/services.dart';
import 'package:mime/mime.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

import '../core/client.dart';
import '../core/protocol.dart';
import '../core/store.dart';
import '../core/text.dart';

const _channel = MethodChannel('nexora/files');

Future<Directory> _incoming() async => Directory(p.join((await getTemporaryDirectory()).path, 'incoming'));

Future<Directory> _privateFolder() async =>
    (Platform.isAndroid ? await getExternalStorageDirectory() : null) ?? await getApplicationDocumentsDirectory();

/// Transferências/Nexora Drop, através do sistema (Android 10 ou mais recente).
class _AndroidDownloads extends FileStore {
  @override
  String get label => 'Transferências, pasta Nexora Drop';
  @override
  Future<Directory> temporary() => _incoming();
  @override
  Future<SavedFile> save(File temporary, String path, String type) async {
    final kind = type.isEmpty ? (lookupMimeType(path) ?? '') : type;
    final uri = await _channel.invokeMethod<String>('save', {'source': temporary.path, 'path': path, 'type': kind});
    return SavedFile(uri!, kind);
  }
}

Future<FileStore> openStore() async {
  // Restos de uma transferência que a app não chegou a terminar.
  final incoming = await _incoming();
  if (await incoming.exists()) await incoming.delete(recursive: true);
  if (Platform.isAndroid && await _channel.invokeMethod<bool>('publicDownloads') == true) return _AndroidDownloads();
  return FolderStore(
    label: Platform.isIOS ? 'Ficheiros, pasta Nexora Drop' : 'pasta da aplicação',
    root: _privateFolder,
    temp: _incoming,
  );
}

Future<Outbound> _describe(PlatformFile file) async {
  final size = await file.length() ?? await file.readAsByteStream().fold<int>(0, (n, part) => n + part.length);
  return Outbound(FileMeta(file.name, size, lookupMimeType(file.name) ?? ''), file.readAsByteStream);
}

Future<List<Outbound>> pickFiles({bool media = false}) async {
  final picked = await FilePicker.pickFiles(type: media ? FileType.media : FileType.any);
  return [for (final file in picked) await _describe(file)];
}

/// Ficheiros enviados para a app pelo menu Partilhar do Android.
Future<List<Outbound>> takeShared() async {
  if (!Platform.isAndroid) return const [];
  final list = await _channel.invokeListMethod<Map<Object?, Object?>>('takeShared') ?? const [];
  return [
    for (final item in list)
      if (File(item['path']! as String) case final file)
        Outbound(FileMeta(item['name']! as String, await file.length(), item['type']! as String), file.openRead),
  ];
}

void onShared(void Function() listener) {
  _channel.setMethodCallHandler((call) async {
    if (call.method == 'shared') listener();
  });
}

bool get canOpenDirectly => Platform.isAndroid;

/// Devolve false se nenhuma aplicação souber abrir o ficheiro.
Future<bool> openSaved(SavedFile file) async =>
    file.location.startsWith('content:') &&
    await _channel.invokeMethod<bool>('open', {'location': file.location, 'type': file.type}) == true;

/// No iPhone, a folha de partilha é o caminho para as Fotografias e para outras aplicações.
Future<void> shareSaved(List<SavedFile> files, Rect origin) => SharePlus.instance.share(
  ShareParams(
    files: [for (final f in files) XFile(f.location, mimeType: f.type.isEmpty ? null : f.type, name: baseName(f.location))],
    sharePositionOrigin: origin,
  ),
);
