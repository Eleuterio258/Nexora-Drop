import 'dart:math';
import 'dart:typed_data';

final _random = Random.secure();

String toHex(List<int> bytes) => [for (final b in bytes) b.toRadixString(16).padLeft(2, '0')].join();

Uint8List fromHex(String hex) {
  if (hex.length.isOdd) throw const FormatException('hexadecimal incompleto');
  return Uint8List.fromList([for (var i = 0; i < hex.length; i += 2) int.parse(hex.substring(i, i + 2), radix: 16)]);
}

String randomHex(int bytes) => toHex([for (var i = 0; i < bytes; i++) _random.nextInt(256)]);
