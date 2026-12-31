import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:cryptography/cryptography.dart';
import 'package:cryptography/dart.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:nexora_drop/core/blake3.dart';
import 'package:nexora_drop/core/chacha.dart';
import 'package:nexora_drop/core/hex.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/secure.dart';
import 'package:nexora_drop/core/text.dart';

/// `web_vectors.json` foi gerado pelo código TypeScript de `apps/web`.
void main() {
  final v = jsonDecode(File('test/data/web_vectors.json').readAsStringSync()) as Json;
  Uint8List sequence(int n) => Uint8List.fromList([for (var i = 0; i < n; i++) i % 251]);

  test('BLAKE3 igual ao da versão web', () {
    (v['blake3'] as Json).forEach((n, hash) {
      final data = sequence(int.parse(n));
      expect(Blake3.hash(data), hash, reason: '$n bytes');
      final parts = Blake3();
      for (var i = 0; i < data.length; i += 777) {
        parts.add(data.sublist(i, i + 777 > data.length ? data.length : i + 777));
      }
      expect(parts.digest(), hash, reason: '$n bytes, aos poucos');
    });
  });

  test('chaves, palavras e blocos cifrados iguais aos da versão web', () async {
    final a = await OwnKeys.create(seed: fromHex(v['a']['secret'] as String));
    final b = await OwnKeys.create(seed: fromHex(v['b']['secret'] as String));
    expect(a.publicHex, v['a']['pub']);
    expect(commitment(a.publicHex), v['commit']);
    final sid = v['sid'] as String;
    final ka = await deriveKeys(a, b.publicHex, initiator: true, sid: sid);
    final kb = await deriveKeys(b, a.publicHex, initiator: false, sid: sid);
    expect(toHex(ka.send), v['send']);
    expect(toHex(ka.receive), v['receive']);
    expect(ka.words, v['words']);
    expect(kb.words, v['words']);
    final sealed = (v['sealed'] as List).cast<String>();
    final tx = SecureChannel(ka), rx = SecureChannel(kb);
    expect(toHex(tx.seal(encodeControl({'t': 'accept', 'id': 1}).single)), sealed[0]);
    expect(toHex(tx.seal(encodeChunk(7, sequence(100)))), sealed[1]);
    final decoder = FrameDecoder();
    expect((decoder.push(rx.open(fromHex(sealed[0])))! as ControlFrame).message, {'t': 'accept', 'id': 1});
    expect((decoder.push(rx.open(fromHex(sealed[1])))! as ChunkFrame).data, sequence(100));
    expect(() => rx.open(fromHex(sealed[1])), throwsA(anything), reason: 'bloco repetido');
    final changed = fromHex(sealed[0])..[0] ^= 1;
    expect(() => SecureChannel(kb).open(changed), throwsA(anything), reason: 'bloco alterado');
  });

  test('ChaCha20-Poly1305 igual ao do pacote cryptography', () async {
    final reference = DartChacha20.poly1305Aead();
    final random = Random(1);
    Uint8List some(int n) => Uint8List.fromList([for (var i = 0; i < n; i++) random.nextInt(256)]);
    final sizes = [for (var i = 0; i < 300; i++) i, 1023, 1024, 65477, chunkBytes + 5];
    for (final size in sizes) {
      // Bytes a 0xff levam as contas do Poly1305 ao limite.
      final key = some(32), nonce = some(12);
      final plain = size.isEven ? some(size) : (Uint8List(size)..fillRange(0, size, 0xff));
      final box = await reference.encrypt(plain, secretKey: SecretKeyData(key), nonce: nonce);
      final own = ChaCha20Poly1305(key);
      final sealed = own.seal(nonce, plain);
      expect(toHex(sealed), toHex([...box.cipherText, ...box.mac.bytes]), reason: '$size bytes');
      expect(own.open(nonce, sealed), plain);
      expect(() => own.open(nonce, sealed..[random.nextInt(sealed.length)] ^= 1 << random.nextInt(8)), throwsFormatException);
    }
  });

  test('nomes de ficheiros tratados como na versão web', () {
    (v['paths'] as Json).forEach((from, to) => expect(safePath(from), to));
    for (final pair in v['numbered'] as List) {
      expect(numbered(pair[0] as String, 2), pair[1]);
    }
    expect(validateOffer([{'path': 'a', 'size': -1}]), isNull);
    expect(validateOffer([{'path': 'a', 'size': 1.5}]), isNull);
    expect(validateOffer([{'path': 'a.txt', 'size': 1}, {'path': 'A.txt', 'size': 2}])!.map((f) => f.path), ['a.txt', 'A (2).txt']);
  });

  test('endereços e QR Codes', () {
    expect(parseQr('http://192.168.1.20:8787/#c=012345'), (server: Uri.parse('http://192.168.1.20:8787'), code: '012345'));
    expect(parseQr('https://exemplo.com/'), isNull);
    expect(parseServer('192.168.1.20:8787').toString(), 'http://192.168.1.20:8787');
    expect(parseServer('drop.exemplo.co.mz').toString(), 'https://drop.exemplo.co.mz');
    expect(parseServer('ftp://x'), isNull);
    expect(formatBytes(1500000), '1,5 MB');
  });
}
