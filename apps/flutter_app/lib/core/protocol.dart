import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

/// Valores e formatos iguais aos de `apps/web/src/lib/protocol.ts`.
const chunkBytes = 64 * 1024 - 64;
const windowBytes = 8 * 1024 * 1024;
const ackBytes = 256 * 1024;
const maxFiles = 5000;
const maxSafeInteger = 9007199254740991;
const _controlPart = 60 * 1024;
const _maxControl = 4 * 1024 * 1024;

const _typeControlPart = 0, _typeControlEnd = 1, _typeChunk = 2;

typedef Json = Map<String, dynamic>;

class FileMeta {
  final String path;
  final int size;
  final String type;
  const FileMeta(this.path, this.size, this.type);
  Json toJson() => {'path': path, 'size': size, 'type': type};
}

List<Uint8List> encodeControl(Json message) {
  final body = utf8.encode(jsonEncode(message));
  return [
    for (var at = 0; at < body.length; at += _controlPart)
      Uint8List(min(_controlPart, body.length - at) + 1)
        ..[0] = at + _controlPart >= body.length ? _typeControlEnd : _typeControlPart
        ..setRange(1, min(_controlPart, body.length - at) + 1, body, at),
  ];
}

Uint8List encodeChunk(int id, Uint8List data) {
  final frame = Uint8List(data.length + 5)..[0] = _typeChunk;
  ByteData.sublistView(frame).setUint32(1, id);
  return frame..setRange(5, frame.length, data);
}

sealed class Frame {}

class ControlFrame extends Frame {
  final Json message;
  ControlFrame(this.message);
}

class ChunkFrame extends Frame {
  final int id;
  final Uint8List data;
  ChunkFrame(this.id, this.data);
}

class FrameDecoder {
  BytesBuilder _parts = BytesBuilder();

  Frame? push(Uint8List frame) {
    if (frame.isEmpty) throw const FormatException('quadro vazio');
    if (frame[0] == _typeChunk && frame.length > 5) {
      return ChunkFrame(ByteData.sublistView(frame).getUint32(1), Uint8List.sublistView(frame, 5));
    }
    if (frame[0] != _typeControlPart && frame[0] != _typeControlEnd) throw const FormatException('quadro desconhecido');
    _parts.add(Uint8List.sublistView(frame, 1));
    if (_parts.length > _maxControl) throw const FormatException('mensagem demasiado grande');
    if (frame[0] == _typeControlPart) return null;
    final body = _parts.takeBytes();
    _parts = BytesBuilder();
    final message = jsonDecode(utf8.decode(body));
    if (message is! Json) throw const FormatException('mensagem inválida');
    return ControlFrame(message);
  }
}

final _separators = RegExp(r'[/\\]+');
final _forbidden = RegExp(r'[\p{Cc}\p{Cf}<>:"|?*]', unicode: true);
final _edges = RegExp(r'^\s+|[\s.]+$');
final _reserved = RegExp(r'^(con|prn|aux|nul|com\d|lpt\d)(\.|$)', caseSensitive: false);

/// Os nomes vêm do outro dispositivo: nunca podem sair da pasta de destino.
String safePath(String path) {
  final parts = path
      .split(_separators)
      .map((p) {
        final clean = p.replaceAll(_forbidden, '_').replaceAll(_edges, '');
        return clean.length > 180 ? String.fromCharCodes(clean.runes.take(170)) : clean;
      })
      .where((p) => p.isNotEmpty && p != '.' && p != '..')
      .map((p) => _reserved.hasMatch(p) ? '_$p' : p)
      .toList();
  final kept = parts.length > 32 ? parts.sublist(parts.length - 32) : parts;
  return kept.isEmpty ? 'ficheiro' : kept.join('/');
}

/// "foto.jpg" → "foto (2).jpg" quando o nome já existe.
String numbered(String path, int n) {
  final slash = path.lastIndexOf('/') + 1;
  final dot = path.lastIndexOf('.');
  return dot > slash ? '${path.substring(0, dot)} ($n)${path.substring(dot)}' : '$path ($n)';
}

final _mime = RegExp(r'^[\w.+-]+/[\w.+-]+$');

List<FileMeta>? validateOffer(Object? files) {
  if (files is! List || files.isEmpty || files.length > maxFiles) return null;
  final used = <String>{};
  final out = <FileMeta>[];
  var total = 0;
  for (final f in files) {
    if (f is! Map) return null;
    final path = f['path'], size = f['size'], type = f['type'];
    if (path is! String || path.length > 2048 || size is! int || size < 0 || size > maxSafeInteger) return null;
    total += size;
    if (total > maxSafeInteger) return null;
    final base = safePath(path);
    var name = base;
    for (var n = 2; !used.add(name.toLowerCase()); n++) {
      name = numbered(base, n);
    }
    out.add(FileMeta(name, size, type is String && _mime.hasMatch(type) ? type : ''));
  }
  return out;
}
