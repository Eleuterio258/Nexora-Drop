import 'dart:convert';
import 'dart:typed_data';

import 'package:cryptography/cryptography.dart';
import 'package:cryptography/dart.dart';

import 'blake3.dart';
import 'chacha.dart';
import 'hex.dart';

/// Tem de ser igual, palavra por palavra, à lista em `apps/web/src/lib/crypto.ts`.
final _words =
    ('água amigo areia arroz avião azul banco barco bola bosque braço cabra caju café caneta carro '
            'casa chave chuva coco copo corda dado dente disco escada escola espelho estrela faca farol festa '
            'flor fogo folha gato gelo girafa igreja ilha janela jornal lago leão livro lua mala manga '
            'mapa mesa milho moeda navio ninho nuvem olho ovo pão pedra peixe ponte porta rádio sino')
        .split(' ');

const _x25519 = DartX25519();

class OwnKeys {
  final SimpleKeyPair pair;
  final String publicHex;
  OwnKeys._(this.pair, this.publicHex);

  static Future<OwnKeys> create({List<int>? seed}) async {
    final pair = seed == null ? await _x25519.newKeyPair() : await _x25519.newKeyPairFromSeed(seed);
    return OwnKeys._(pair, toHex((await pair.extractPublicKey()).bytes));
  }
}

/// Quem inicia compromete-se com a sua chave antes de ver a do outro.
String commitment(String publicHex) => Blake3.hash(fromHex(publicHex));

class SessionKeys {
  final Uint8List send;
  final Uint8List receive;
  final List<String> words;
  SessionKeys(this.send, this.receive, this.words);
}

Future<SessionKeys> deriveKeys(OwnKeys own, String peerHex, {required bool initiator, required String sid}) async {
  final peer = fromHex(peerHex);
  if (peer.length != 32) throw const FormatException('chave pública inválida');
  final shared = await _x25519.sharedSecretKey(
    keyPair: own.pair,
    remotePublicKey: SimplePublicKey(peer, type: KeyPairType.x25519),
  );
  final secret = await shared.extractBytes();
  if (secret.every((b) => b == 0)) throw const FormatException('chave pública inválida');
  final (a, b) = initiator ? (own.publicHex, peerHex) : (peerHex, own.publicHex);
  final okm = await Hkdf(hmac: Hmac.sha256(), outputLength: 68)
      .deriveKey(
        secretKey: SecretKey(secret),
        nonce: fromHex(sid),
        info: [...utf8.encode('nexora-drop/web/1'), ...fromHex(a), ...fromHex(b)],
      )
      .then((k) => k.extractBytes())
      .then(Uint8List.fromList);
  final ab = okm.sublist(0, 32), ba = okm.sublist(32, 64);
  return SessionKeys(
    initiator ? ab : ba,
    initiator ? ba : ab,
    [for (final byte in okm.sublist(64)) _words[byte & 63]],
  );
}

/// Contador implícito: um bloco perdido, repetido ou trocado de ordem falha a autenticação.
class SecureChannel {
  final ChaCha20Poly1305 _out;
  final ChaCha20Poly1305 _in;
  int _sent = 0;
  int _received = 0;

  SecureChannel(SessionKeys keys) : _out = ChaCha20Poly1305(keys.send), _in = ChaCha20Poly1305(keys.receive);

  static Uint8List _nonce(int n) {
    final nonce = Uint8List(12);
    ByteData.sublistView(nonce)
      ..setUint32(4, n >> 32)
      ..setUint32(8, n & 0xffffffff);
    return nonce;
  }

  Uint8List seal(Uint8List plain) => _out.seal(_nonce(_sent++), plain);

  /// Lança se o bloco tiver sido alterado.
  Uint8List open(Uint8List sealed) => _in.open(_nonce(_received++), sealed);
}
