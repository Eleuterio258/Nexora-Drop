// ignore_for_file: avoid_print
import 'dart:typed_data';
import 'package:nexora_drop/core/blake3.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/secure.dart';
import 'package:nexora_drop/core/hex.dart';

/// dart compile exe tool/bench.dart -o /tmp/bench && /tmp/bench
Future<void> main() async {
  const rounds = 1600;
  final data = Uint8List(chunkBytes);
  final mb = rounds * chunkBytes / 1e6;
  final a = await OwnKeys.create(), b = await OwnKeys.create();
  final channel = SecureChannel(await deriveKeys(a, b.publicHex, initiator: true, sid: randomHex(16)));
  var w = Stopwatch()..start();
  for (var i = 0; i < rounds; i++) {
    channel.seal(data);
  }
  print('ChaCha20-Poly1305: ${(mb / w.elapsedMilliseconds * 1000).round()} MB/s');
  final h = Blake3();
  w = Stopwatch()..start();
  for (var i = 0; i < rounds; i++) {
    h.add(data);
  }
  print('BLAKE3: ${(mb / w.elapsedMilliseconds * 1000).round()} MB/s');
}
