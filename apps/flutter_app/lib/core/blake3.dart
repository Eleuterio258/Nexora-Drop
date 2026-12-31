import 'dart:typed_data';

import 'hex.dart';

const _iv = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
const _chunkStart = 1, _chunkEnd = 2, _parent = 4, _root = 8;

/// Ordem das palavras da mensagem em cada uma das 7 rondas.
final _schedule = Uint8List.fromList(const [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8, 3, 4, 10, 12, 13, 2, 7, 14, 6, 5, 9, 0, 11, 15, 8, 1, 10, 7, 12, 9, 14, 3, 13, 15, 4, 0, 11, 2, 5, 8, 1, 6, 12, 13, 9, 11, 15, 10, 14, 8, 7, 2, 5, 3, 0, 1, 6, 4, 9, 14, 11, 5, 8, 12, 15, 1, 13, 3, 0, 10, 2, 6, 4, 7, 11, 15, 5, 0, 1, 9, 8, 6, 14, 10, 2, 12, 3, 4, 7, 13]);

/// BLAKE3 incremental, sem chave e com saída de 32 bytes.
/// Verificado em `test/crypto_test.dart` contra a implementação usada na versão web.
class Blake3 {
  final _cv = Uint32List(8);
  final _block = Uint8List(64);
  final _words = Uint32List(16);
  final _out = Uint32List(8);
  final List<Uint32List> _stack = [];
  int _blockLength = 0;
  int _blocks = 0;
  int _chunk = 0;

  Blake3() {
    _cv.setAll(0, _iv);
  }

  static String hash(List<int> data) => (Blake3()..add(data)).digest();

  void add(List<int> data) {
    var at = 0;
    while (at < data.length) {
      if (_blockLength == 64) {
        // O bloco só é fechado quando há mais dados: o último precisa de marcas próprias.
        if (_blocks == 15) {
          _load(_block);
          _compress(_cv, _chunk, 64, _flags | _chunkEnd);
          _push(Uint32List.fromList(_out));
          _chunk++;
          _cv.setAll(0, _iv);
          _blocks = 0;
        } else {
          _load(_block);
          _compress(_cv, _chunk, 64, _flags);
          _cv.setAll(0, _out);
          _blocks++;
        }
        _blockLength = 0;
      }
      final left = data.length - at;
      final take = left < 64 - _blockLength ? left : 64 - _blockLength;
      _block.setRange(_blockLength, _blockLength + take, data, at);
      _blockLength += take;
      at += take;
    }
  }

  String digest() {
    _block.fillRange(_blockLength, 64, 0);
    _load(_block);
    final flags = _flags | _chunkEnd;
    if (_stack.isEmpty) {
      _compress(_cv, 0, _blockLength, flags | _root);
    } else {
      _compress(_cv, _chunk, _blockLength, flags);
      for (var i = _stack.length - 1; i >= 0; i--) {
        _parentOf(_stack[i], Uint32List.fromList(_out), i == 0 ? _root : 0);
      }
    }
    final bytes = ByteData(32);
    for (var i = 0; i < 8; i++) {
      bytes.setUint32(i * 4, _out[i], Endian.little);
    }
    return toHex(bytes.buffer.asUint8List());
  }

  int get _flags => _blocks == 0 ? _chunkStart : 0;

  void _push(Uint32List cv) {
    var node = cv;
    // Cada zero à direita no número de partes completas fecha uma subárvore.
    for (var total = _chunk + 1; total.isEven; total >>= 1) {
      _parentOf(_stack.removeLast(), node, 0);
      node = Uint32List.fromList(_out);
    }
    _stack.add(node);
  }

  void _parentOf(Uint32List left, Uint32List right, int extra) {
    _words.setAll(0, left);
    _words.setAll(8, right);
    _compress(_iv, 0, 64, _parent | extra);
  }

  void _load(Uint8List block) {
    for (var i = 0, j = 0; i < 16; i++, j += 4) {
      _words[i] = block[j] | (block[j + 1] << 8) | (block[j + 2] << 16) | (block[j + 3] << 24);
    }
  }

  void _compress(List<int> cv, int counter, int length, int flags) {
    final m = _words, s = _schedule;
    var v0 = cv[0], v1 = cv[1], v2 = cv[2], v3 = cv[3], v4 = cv[4], v5 = cv[5], v6 = cv[6], v7 = cv[7];
    var v8 = _iv[0], v9 = _iv[1], v10 = _iv[2], v11 = _iv[3];
    var v12 = counter & 0xffffffff, v13 = counter >> 32, v14 = length, v15 = flags;
    int t;
    for (var r = 0; r < 112; r += 16) {
      v0 = (v0 + v4 + m[s[r + 0]]) & 0xffffffff;
      t = v12 ^ v0;
      v12 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v8 = (v8 + v12) & 0xffffffff;
      t = v4 ^ v8;
      v4 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v0 = (v0 + v4 + m[s[r + 1]]) & 0xffffffff;
      t = v12 ^ v0;
      v12 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v8 = (v8 + v12) & 0xffffffff;
      t = v4 ^ v8;
      v4 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v1 = (v1 + v5 + m[s[r + 2]]) & 0xffffffff;
      t = v13 ^ v1;
      v13 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v9 = (v9 + v13) & 0xffffffff;
      t = v5 ^ v9;
      v5 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v1 = (v1 + v5 + m[s[r + 3]]) & 0xffffffff;
      t = v13 ^ v1;
      v13 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v9 = (v9 + v13) & 0xffffffff;
      t = v5 ^ v9;
      v5 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v2 = (v2 + v6 + m[s[r + 4]]) & 0xffffffff;
      t = v14 ^ v2;
      v14 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v10 = (v10 + v14) & 0xffffffff;
      t = v6 ^ v10;
      v6 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v2 = (v2 + v6 + m[s[r + 5]]) & 0xffffffff;
      t = v14 ^ v2;
      v14 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v10 = (v10 + v14) & 0xffffffff;
      t = v6 ^ v10;
      v6 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v3 = (v3 + v7 + m[s[r + 6]]) & 0xffffffff;
      t = v15 ^ v3;
      v15 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v11 = (v11 + v15) & 0xffffffff;
      t = v7 ^ v11;
      v7 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v3 = (v3 + v7 + m[s[r + 7]]) & 0xffffffff;
      t = v15 ^ v3;
      v15 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v11 = (v11 + v15) & 0xffffffff;
      t = v7 ^ v11;
      v7 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v0 = (v0 + v5 + m[s[r + 8]]) & 0xffffffff;
      t = v15 ^ v0;
      v15 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v10 = (v10 + v15) & 0xffffffff;
      t = v5 ^ v10;
      v5 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v0 = (v0 + v5 + m[s[r + 9]]) & 0xffffffff;
      t = v15 ^ v0;
      v15 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v10 = (v10 + v15) & 0xffffffff;
      t = v5 ^ v10;
      v5 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v1 = (v1 + v6 + m[s[r + 10]]) & 0xffffffff;
      t = v12 ^ v1;
      v12 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v11 = (v11 + v12) & 0xffffffff;
      t = v6 ^ v11;
      v6 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v1 = (v1 + v6 + m[s[r + 11]]) & 0xffffffff;
      t = v12 ^ v1;
      v12 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v11 = (v11 + v12) & 0xffffffff;
      t = v6 ^ v11;
      v6 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v2 = (v2 + v7 + m[s[r + 12]]) & 0xffffffff;
      t = v13 ^ v2;
      v13 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v8 = (v8 + v13) & 0xffffffff;
      t = v7 ^ v8;
      v7 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v2 = (v2 + v7 + m[s[r + 13]]) & 0xffffffff;
      t = v13 ^ v2;
      v13 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v8 = (v8 + v13) & 0xffffffff;
      t = v7 ^ v8;
      v7 = ((t >> 7) | (t << 25)) & 0xffffffff;
      v3 = (v3 + v4 + m[s[r + 14]]) & 0xffffffff;
      t = v14 ^ v3;
      v14 = ((t >> 16) | (t << 16)) & 0xffffffff;
      v9 = (v9 + v14) & 0xffffffff;
      t = v4 ^ v9;
      v4 = ((t >> 12) | (t << 20)) & 0xffffffff;
      v3 = (v3 + v4 + m[s[r + 15]]) & 0xffffffff;
      t = v14 ^ v3;
      v14 = ((t >> 8) | (t << 24)) & 0xffffffff;
      v9 = (v9 + v14) & 0xffffffff;
      t = v4 ^ v9;
      v4 = ((t >> 7) | (t << 25)) & 0xffffffff;
    }
    _out[0] = v0 ^ v8;
    _out[1] = v1 ^ v9;
    _out[2] = v2 ^ v10;
    _out[3] = v3 ^ v11;
    _out[4] = v4 ^ v12;
    _out[5] = v5 ^ v13;
    _out[6] = v6 ^ v14;
    _out[7] = v7 ^ v15;
  }
}
