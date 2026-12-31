import 'dart:typed_data';

/// ChaCha20-Poly1305 (RFC 8439), sem dados adicionais e optimizado para blocos de 64 KiB: a
/// implementação em Dart do pacote `cryptography` é demasiado lenta para uma rede Wi-Fi rápida.
/// `test/crypto_test.dart` compara-a com esse pacote e com a da versão web.
class ChaCha20Poly1305 {
  static const tagLength = 16;

  final Uint32List _state = Uint32List(16);
  final Uint32List _keystream = Uint32List(16);

  ChaCha20Poly1305(Uint8List key) {
    if (key.length != 32) throw ArgumentError('a chave tem de ter 32 bytes');
    if (Endian.host != Endian.little) throw UnsupportedError('processador não suportado');
    _state.setAll(0, const [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]);
    final k = ByteData.sublistView(key);
    for (var i = 0; i < 8; i++) {
      _state[4 + i] = k.getUint32(i * 4, Endian.little);
    }
  }

  /// Devolve o conteúdo cifrado seguido dos 16 bytes de autenticação.
  Uint8List seal(Uint8List nonce, Uint8List plain) {
    final length = plain.length;
    // Arredondado a blocos inteiros, para cifrar sempre palavras de 32 bits.
    final words = Uint32List(((length + 63) >> 6) * 16 + 4);
    final bytes = words.buffer.asUint8List()..setRange(0, length, plain);
    final poly = _begin(nonce);
    _xor(words, (length + 63) >> 6);
    final result = Uint8List.sublistView(bytes, 0, length + tagLength);
    result.setRange(length, length + tagLength, poly.tag(bytes, length));
    return result;
  }

  /// Lança [FormatException] sem devolver nada se a autenticação falhar.
  Uint8List open(Uint8List nonce, Uint8List sealed) {
    final length = sealed.length - tagLength;
    if (length < 0) throw const FormatException('bloco curto');
    final words = Uint32List(((length + 63) >> 6) * 16 + 4);
    final bytes = words.buffer.asUint8List()..setRange(0, length, sealed);
    final tag = _begin(nonce).tag(bytes, length);
    var difference = 0;
    for (var i = 0; i < tagLength; i++) {
      difference |= tag[i] ^ sealed[length + i];
    }
    if (difference != 0) throw const FormatException('bloco alterado');
    _xor(words, (length + 63) >> 6);
    return Uint8List.sublistView(bytes, 0, length);
  }

  /// O bloco 0 dá a chave do Poly1305; os dados começam no bloco 1.
  _Poly1305 _begin(Uint8List nonce) {
    final n = ByteData.sublistView(nonce);
    _state[12] = 0;
    for (var i = 0; i < 3; i++) {
      _state[13 + i] = n.getUint32(i * 4, Endian.little);
    }
    _block();
    return _Poly1305(Uint32List.fromList(_keystream.sublist(0, 8)));
  }

  void _xor(Uint32List words, int blocks) {
    final k = _keystream;
    for (var b = 0, at = 0; b < blocks; b++, at += 16) {
      _state[12] = b + 1;
      _block();
      for (var i = 0; i < 16; i++) {
        words[at + i] ^= k[i];
      }
    }
  }

  void _block() {
    final s = _state, out = _keystream;
    var x0 = s[0], x1 = s[1], x2 = s[2], x3 = s[3], x4 = s[4], x5 = s[5], x6 = s[6], x7 = s[7], x8 = s[8], x9 = s[9], x10 = s[10], x11 = s[11], x12 = s[12], x13 = s[13], x14 = s[14], x15 = s[15];
    int t;
    for (var r = 0; r < 10; r++) {
      x0 = (x0 + x4) & 0xffffffff;
      t = x12 ^ x0;
      x12 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x8 = (x8 + x12) & 0xffffffff;
      t = x4 ^ x8;
      x4 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x0 = (x0 + x4) & 0xffffffff;
      t = x12 ^ x0;
      x12 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x8 = (x8 + x12) & 0xffffffff;
      t = x4 ^ x8;
      x4 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x1 = (x1 + x5) & 0xffffffff;
      t = x13 ^ x1;
      x13 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x9 = (x9 + x13) & 0xffffffff;
      t = x5 ^ x9;
      x5 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x1 = (x1 + x5) & 0xffffffff;
      t = x13 ^ x1;
      x13 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x9 = (x9 + x13) & 0xffffffff;
      t = x5 ^ x9;
      x5 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x2 = (x2 + x6) & 0xffffffff;
      t = x14 ^ x2;
      x14 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x10 = (x10 + x14) & 0xffffffff;
      t = x6 ^ x10;
      x6 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x2 = (x2 + x6) & 0xffffffff;
      t = x14 ^ x2;
      x14 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x10 = (x10 + x14) & 0xffffffff;
      t = x6 ^ x10;
      x6 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x3 = (x3 + x7) & 0xffffffff;
      t = x15 ^ x3;
      x15 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x11 = (x11 + x15) & 0xffffffff;
      t = x7 ^ x11;
      x7 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x3 = (x3 + x7) & 0xffffffff;
      t = x15 ^ x3;
      x15 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x11 = (x11 + x15) & 0xffffffff;
      t = x7 ^ x11;
      x7 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x0 = (x0 + x5) & 0xffffffff;
      t = x15 ^ x0;
      x15 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x10 = (x10 + x15) & 0xffffffff;
      t = x5 ^ x10;
      x5 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x0 = (x0 + x5) & 0xffffffff;
      t = x15 ^ x0;
      x15 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x10 = (x10 + x15) & 0xffffffff;
      t = x5 ^ x10;
      x5 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x1 = (x1 + x6) & 0xffffffff;
      t = x12 ^ x1;
      x12 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x11 = (x11 + x12) & 0xffffffff;
      t = x6 ^ x11;
      x6 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x1 = (x1 + x6) & 0xffffffff;
      t = x12 ^ x1;
      x12 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x11 = (x11 + x12) & 0xffffffff;
      t = x6 ^ x11;
      x6 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x2 = (x2 + x7) & 0xffffffff;
      t = x13 ^ x2;
      x13 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x8 = (x8 + x13) & 0xffffffff;
      t = x7 ^ x8;
      x7 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x2 = (x2 + x7) & 0xffffffff;
      t = x13 ^ x2;
      x13 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x8 = (x8 + x13) & 0xffffffff;
      t = x7 ^ x8;
      x7 = ((t << 7) | (t >> 25)) & 0xffffffff;
      x3 = (x3 + x4) & 0xffffffff;
      t = x14 ^ x3;
      x14 = ((t << 16) | (t >> 16)) & 0xffffffff;
      x9 = (x9 + x14) & 0xffffffff;
      t = x4 ^ x9;
      x4 = ((t << 12) | (t >> 20)) & 0xffffffff;
      x3 = (x3 + x4) & 0xffffffff;
      t = x14 ^ x3;
      x14 = ((t << 8) | (t >> 24)) & 0xffffffff;
      x9 = (x9 + x14) & 0xffffffff;
      t = x4 ^ x9;
      x4 = ((t << 7) | (t >> 25)) & 0xffffffff;
    }
    out[0] = x0 + s[0];
    out[1] = x1 + s[1];
    out[2] = x2 + s[2];
    out[3] = x3 + s[3];
    out[4] = x4 + s[4];
    out[5] = x5 + s[5];
    out[6] = x6 + s[6];
    out[7] = x7 + s[7];
    out[8] = x8 + s[8];
    out[9] = x9 + s[9];
    out[10] = x10 + s[10];
    out[11] = x11 + s[11];
    out[12] = x12 + s[12];
    out[13] = x13 + s[13];
    out[14] = x14 + s[14];
    out[15] = x15 + s[15];
  }
}

/// Aritmética módulo 2^130 - 5 com cinco parcelas de 26 bits: os produtos cabem em 64 bits.
class _Poly1305 {
  final Uint32List _k;
  _Poly1305(this._k);

  Uint8List tag(Uint8List data, int length) {
    final k = _k;
    final r0 = k[0] & 0x3ffffff;
    final r1 = ((k[0] >> 26) | (k[1] << 6)) & 0x3ffff03;
    final r2 = ((k[1] >> 20) | (k[2] << 12)) & 0x3ffc0ff;
    final r3 = ((k[2] >> 14) | (k[3] << 18)) & 0x3f03fff;
    final r4 = (k[3] >> 8) & 0x00fffff;
    final s1 = r1 * 5, s2 = r2 * 5, s3 = r3 * 5, s4 = r4 * 5;
    var h0 = 0, h1 = 0, h2 = 0, h3 = 0, h4 = 0;

    // Os dados são completados com zeros até 16 bytes; no fim entram os dois comprimentos.
    final blocks = (length + 15) >> 4;
    final tail = Uint8List(16);
    if (length & 15 != 0) tail.setRange(0, length & 15, data, (blocks - 1) * 16);
    final lengths = Uint32List(4)..[2] = length;
    final full = Uint32List.sublistView(data, 0, (length >> 4) * 16);
    final tailWords = tail.buffer.asUint32List();
    for (var b = 0; b <= blocks; b++) {
      final Uint32List w;
      var at = 0;
      if (b == blocks) {
        w = lengths;
      } else if ((b + 1) * 16 > length) {
        w = tailWords;
      } else {
        w = full;
        at = b * 4;
      }
      final w0 = w[at], w1 = w[at + 1], w2 = w[at + 2], w3 = w[at + 3];
      h0 += w0 & 0x3ffffff;
      h1 += ((w0 >> 26) | (w1 << 6)) & 0x3ffffff;
      h2 += ((w1 >> 20) | (w2 << 12)) & 0x3ffffff;
      h3 += ((w2 >> 14) | (w3 << 18)) & 0x3ffffff;
      h4 += (w3 >> 8) | 0x1000000;
      final d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
      final d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2 + (d0 >> 26);
      final d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3 + (d1 >> 26);
      final d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4 + (d2 >> 26);
      final d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0 + (d3 >> 26);
      h0 = (d0 & 0x3ffffff) + (d4 >> 26) * 5;
      h1 = (d1 & 0x3ffffff) + (h0 >> 26);
      h0 &= 0x3ffffff;
      h2 = d2 & 0x3ffffff;
      h3 = d3 & 0x3ffffff;
      h4 = d4 & 0x3ffffff;
    }

    // Redução final: subtrai 2^130 - 5 se o valor for maior ou igual.
    h2 += h1 >> 26;
    h1 &= 0x3ffffff;
    h3 += h2 >> 26;
    h2 &= 0x3ffffff;
    h4 += h3 >> 26;
    h3 &= 0x3ffffff;
    h0 += (h4 >> 26) * 5;
    h4 &= 0x3ffffff;
    h1 += h0 >> 26;
    h0 &= 0x3ffffff;
    var g0 = h0 + 5;
    var g1 = h1 + (g0 >> 26);
    var g2 = h2 + (g1 >> 26);
    var g3 = h3 + (g2 >> 26);
    final g4 = h4 + (g3 >> 26) - (1 << 26);
    if (g4 >= 0) {
      h0 = g0 & 0x3ffffff;
      h1 = g1 & 0x3ffffff;
      h2 = g2 & 0x3ffffff;
      h3 = g3 & 0x3ffffff;
      h4 = g4 & 0x3ffffff;
    }

    final out = Uint32List(4);
    var f = ((h0 | (h1 << 26)) & 0xffffffff) + k[4];
    out[0] = f;
    f = (((h1 >> 6) | (h2 << 20)) & 0xffffffff) + k[5] + (f >> 32);
    out[1] = f;
    f = (((h2 >> 12) | (h3 << 14)) & 0xffffffff) + k[6] + (f >> 32);
    out[2] = f;
    f = (((h3 >> 18) | (h4 << 8)) & 0xffffffff) + k[7] + (f >> 32);
    out[3] = f;
    return out.buffer.asUint8List();
  }
}
