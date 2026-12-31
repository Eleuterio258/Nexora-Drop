import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'hex.dart';
import 'protocol.dart';

const relayIdBytes = 16;
const _closeReplaced = 4001;

class Peer {
  final String id, name, kind, os;
  final int epoch;

  /// Identifica uma app ou um executável, para não aparecer duas vezes. Ausente nos navegadores.
  final String? instance;
  const Peer({required this.id, required this.name, required this.kind, required this.os, required this.epoch, this.instance});

  Peer withId(String id) => Peer(id: id, name: name, kind: kind, os: os, epoch: epoch, instance: instance);

  static Peer? parse(Object? j) => j is Map && j['id'] is String
      ? Peer(
          id: j['id'] as String,
          name: '${j['name'] ?? 'Dispositivo'}',
          kind: '${j['kind'] ?? 'computer'}',
          os: '${j['os'] ?? ''}',
          epoch: j['epoch'] is int ? j['epoch'] as int : 0,
          instance: j['instance'] is String ? j['instance'] as String : null,
        )
      : null;
}

/// Ligação ao servidor de sinalização, com nova tentativa automática.
class Signaling {
  final Uri origin;
  final Json Function() profile;
  final void Function(Json) onMessage;
  final void Function(String from, Uint8List data) onRelay;
  final void Function(bool online) onStatus;

  /// Tentativas seguidas sem êxito até desistir; null para nunca desistir.
  final int? maxAttempts;
  final void Function()? onGiveUp;

  String _token = randomHex(32);
  WebSocket? _ws;
  Timer? _timer;
  int _attempt = 0;
  int _generation = 0;
  bool _online = false;
  bool _closed = false;
  final List<Json> _queue = [];

  Signaling({
    required this.origin,
    required this.profile,
    required this.onMessage,
    required this.onRelay,
    required this.onStatus,
    this.maxAttempts,
    this.onGiveUp,
  }) {
    unawaited(_open());
  }

  Future<void> _open() async {
    final generation = ++_generation;
    _timer?.cancel();
    bool stale() => _closed || generation != _generation;
    try {
      final url = origin.replace(scheme: origin.scheme == 'https' ? 'wss' : 'ws', path: '/ws');
      final ws = await WebSocket.connect('$url', compression: CompressionOptions.compressionOff)
          .timeout(const Duration(seconds: 10));
      if (stale()) return unawaited(ws.close());
      _ws = ws;
      ws.pingInterval = const Duration(seconds: 20);
      ws.add(jsonEncode({'t': 'hello', 'token': _token, ...profile()}));
      await for (final data in ws) {
        if (stale()) return unawaited(ws.close());
        _receive(data);
      }
      // Outra ligação ficou com este identificador: passa a ser um dispositivo próprio.
      if (ws.closeCode == _closeReplaced) _token = randomHex(32);
    } catch (_) {
      // Sem rede, servidor desligado ou resposta inválida: segue para nova tentativa.
      if (!stale()) unawaited(_ws?.close());
    }
    if (stale()) return;
    _ws = null;
    _online = false;
    onStatus(false);
    if (maxAttempts != null && _attempt >= maxAttempts!) {
      close();
      return onGiveUp?.call();
    }
    final delay = min(10000, 400 * pow(2, min(_attempt++, 6)).toInt());
    _timer = Timer(Duration(milliseconds: delay), () => unawaited(_open()));
  }

  void _receive(dynamic data) {
    if (data is String) {
      final message = jsonDecode(data);
      if (message is! Json) return;
      onMessage(message);
      if (message['t'] == 'welcome') {
        _attempt = 0;
        _online = true;
        onStatus(true);
        final waiting = [..._queue];
        _queue.clear();
        waiting.forEach(send);
      }
    } else if (data is Uint8List && data.length > relayIdBytes) {
      onRelay(toHex(Uint8List.sublistView(data, 0, relayIdBytes)), Uint8List.sublistView(data, relayIdBytes));
    }
  }

  /// Ao voltar ao primeiro plano, não espera pela próxima tentativa.
  void wake() {
    if (!_closed && _ws == null) {
      _attempt = 0;
      unawaited(_open());
    }
  }

  /// Só o código escrito pela pessoa espera pela ligação. Os sinais perdem a validade, e o código
  /// próprio é pedido quando a ligação abre: pedi-lo duas vezes anularia o que já está no ecrã.
  void send(Json message) {
    final ws = _ws;
    if (_online && ws != null) {
      ws.add(jsonEncode(message));
    } else if (message['t'] == 'code-join') {
      _queue.add(message);
    }
  }

  bool relay(String to, Uint8List data) {
    final ws = _ws;
    if (!_online || ws == null) return false;
    ws.add(Uint8List(relayIdBytes + data.length)
      ..setAll(0, fromHex(to))
      ..setAll(relayIdBytes, data));
    return true;
  }

  void close() {
    _closed = true;
    _online = false;
    _timer?.cancel();
    unawaited(_ws?.close());
    _ws = null;
  }
}
