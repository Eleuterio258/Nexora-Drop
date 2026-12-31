import 'dart:io';
import 'dart:typed_data';

import 'package:path/path.dart' as p;

import 'protocol.dart';

/// Ficheiro já entregue ao destino final.
class SavedFile {
  /// Caminho no disco, ou `content://` no Android.
  final String location;
  final String type;
  const SavedFile(this.location, this.type);
}

/// Onde ficam os ficheiros recebidos, em cada sistema.
abstract class FileStore {
  /// Nome legível do destino, para mostrar à pessoa.
  String get label;
  Future<Directory> temporary();

  /// Move um ficheiro temporário já verificado para o destino, sem substituir nada.
  Future<SavedFile> save(File temporary, String path, String type);
}

/// Guarda numa pasta normal: os Documentos da app no iPhone, visíveis em Ficheiros.
class FolderStore extends FileStore {
  @override
  final String label;
  final Future<Directory> Function() root;
  final Future<Directory> Function() temp;
  FolderStore({required this.label, required this.root, required this.temp});

  @override
  Future<Directory> temporary() => temp();

  @override
  Future<SavedFile> save(File temporary, String path, String type) async {
    final base = (await root()).path;
    var target = p.joinAll([base, ...path.split('/')]);
    for (var n = 2; FileSystemEntity.typeSync(target) != FileSystemEntityType.notFound; n++) {
      target = p.joinAll([base, ...numbered(path, n).split('/')]);
    }
    await Directory(p.dirname(target)).create(recursive: true);
    try {
      await temporary.rename(target);
    } on FileSystemException {
      await temporary.copy(target); // discos diferentes
      await temporary.delete();
    }
    return SavedFile(target, type);
  }
}

/// Escrita sequencial num ficheiro temporário.
class PartFile {
  final File file;
  final RandomAccessFile _out;
  PartFile._(this.file, this._out);

  static Future<PartFile> create(Directory dir, String name) async {
    await dir.create(recursive: true);
    final file = File(p.join(dir.path, name));
    return PartFile._(file, await file.open(mode: FileMode.write));
  }

  Future<void> write(Uint8List data) => _out.writeFrom(data);
  Future<void> finish() => _out.close();
  Future<void> discard() async {
    try {
      await _out.close();
    } on FileSystemException {
      // já estava fechado
    }
    if (await file.exists()) await file.delete();
  }
}
