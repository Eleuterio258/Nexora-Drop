import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';

import 'hex.dart';
import 'protocol.dart';

const defaultPort = 8787;
const _maxDevices = 200;
const _maxPairs = 50;
const _maxMessage = 128 * 1024;
const _codeTtl = Duration(minutes: 5);
const _grace = Duration(seconds: 5);
const _joinAttemptsPerMinute = 10;

const _csp =
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
    "img-src 'self' blob: data:; connect-src 'self' ws: wss:; media-src 'self' blob:; object-src 'none'; "
    "base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Devolve um ficheiro da página web incluída na app, ou null se não existir.
typedef PageLoader = Future<Uint8List?> Function(String path);

bool isLocalAddress(InternetAddress address) {
  if (address.isLoopback || address.isLinkLocal) return true;
  final b = address.rawAddress;
  if (b.length != 4) return b[0] & 0xfe == 0xfc;
  return b[0] == 10 ||
      (b[0] == 172 && b[1] >= 16 && b[1] < 32) ||
      (b[0] == 192 && b[1] == 168) ||
      (b[0] == 100 && b[1] >= 64 && b[1] < 128);
}

class _Device {
  final String id, kind, os;
  final String? instance;
  final int epoch;
  final WebSocket ws;
  final InternetAddress address;
  String name;
  bool visible;
  bool gone = false;
  String lastPeers = '';
  final Set<String> pairs;
  double tokens = 250;
  DateTime refilled = DateTime.now();

  _Device({
    required this.id,
    required this.kind,
    required this.os,
    required this.instance,
    required this.epoch,
    required this.ws,
    required this.address,
    required this.name,
    required this.visible,
    required this.pairs,
  });

  Json get info => {
    'id': id,
    'name': name,
    'kind': kind,
    'os': os,
    'epoch': epoch,
    if (instance != null) 'instance': instance,
  };

  void send(Json message) {
    if (!gone) ws.add(jsonEncode(message));
  }

  void error(String error, [String? peer]) => send({'t': 'error', 'error': error, 'peer': peer});
}

String _clean(Object? value, int max) {
  if (value is! String) return '';
  final text = value.replaceAll(RegExp(r'\p{C}', unicode: true), '').trim();
  return String.fromCharCodes(text.runes.take(max));
}

/// Ponto de encontro dentro da própria app: o mesmo protocolo de `server/signaling` e de
/// `crates/web_host`, para dois telemóveis se ligarem sem computador nem servidor.
class Hub {
  final String instance;
  final HttpServer _server;
  final PageLoader _page;
  final Map<String, _Device> _devices = {};
  final Map<String, ({String owner, DateTime expires})> _codes = {};
  final Map<String, ({int count, DateTime reset})> _attempts = {};
  final _random = Random.secure();
  int _epoch = 0;

  Hub._(this.instance, this._server, this._page) {
    _server.listen(_request, onError: (Object _) {});
  }

  /// Tenta a porta habitual e as nove seguintes. Só escuta em IPv4.
  static Future<Hub> start({required String instance, required PageLoader page, int port = defaultPort}) async {
    for (var p = port; ; p++) {
      try {
        return Hub._(instance, await HttpServer.bind(InternetAddress.anyIPv4, p), page);
      } on SocketException {
        if (p >= port + 9) rethrow;
      }
    }
  }

  int get port => _server.port;

  Future<void> close() async {
    for (final d in [..._devices.values]) {
      unawaited(d.ws.close());
    }
    await _server.close(force: true);
  }

  // ---- HTTP ----

  Future<void> _request(HttpRequest request) async {
    final response = request.response;
    try {
      final host = request.headers.value(HttpHeaders.hostHeader) ?? '';
      final colon = host.lastIndexOf(':');
      final name = colon < 0 ? host : host.substring(0, colon);
      final from = request.connectionInfo?.remoteAddress;
      // Exigir um IP impede que um site da Internet aponte o seu domínio para este telemóvel.
      final validHost = name == 'localhost' || InternetAddress.tryParse(name) != null;
      final origin = request.headers.value('origin');
      if (from == null || !isLocalAddress(from) || !validHost || (origin != null && origin != 'http://$host')) {
        response.statusCode = HttpStatus.forbidden;
        return await response.close();
      }
      if (request.uri.path == '/ws' && WebSocketTransformer.isUpgradeRequest(request)) {
        final ws = await WebSocketTransformer.upgrade(request, compression: CompressionOptions.compressionOff);
        return await _connection(ws, from);
      }
      await _serve(request.uri.path, response);
    } catch (_) {
      // O outro lado desligou a meio, ou o pedido era inválido.
      try {
        await response.close();
      } catch (_) {}
    }
  }

  Future<void> _serve(String path, HttpResponse response) async {
    final name = path == '/' ? 'index.html' : path.substring(1);
    final bytes = name.contains('..') ? null : await _page(name);
    if (bytes == null) {
      response
        ..statusCode = HttpStatus.notFound
        ..headers.contentType = ContentType.text;
      if (name == 'index.html') response.write('Instale a app Nexora Drop neste dispositivo.');
      return response.close();
    }
    const types = {
      'html': 'text/html; charset=utf-8',
      'js': 'text/javascript; charset=utf-8',
      'css': 'text/css; charset=utf-8',
      'svg': 'image/svg+xml',
      'woff2': 'font/woff2',
      'webmanifest': 'application/manifest+json',
    };
    response.headers
      ..set(HttpHeaders.contentTypeHeader, types[name.split('.').last] ?? 'application/octet-stream')
      ..set(HttpHeaders.cacheControlHeader, name.startsWith('assets/') ? 'public, max-age=31536000' : 'no-cache')
      ..set('content-security-policy', _csp)
      ..set('x-content-type-options', 'nosniff')
      ..set('referrer-policy', 'no-referrer');
    response
      ..contentLength = bytes.length
      ..add(bytes);
    return response.close();
  }

  // ---- dispositivos ----

  Future<void> _connection(WebSocket ws, InternetAddress from) async {
    ws.pingInterval = const Duration(seconds: 20);
    _Device? device;
    final hello = Timer(const Duration(seconds: 10), () {
      if (device == null) unawaited(ws.close());
    });
    try {
      await for (final data in ws) {
        final current = device;
        if (data is Uint8List) {
          if (data.length > _maxMessage) break;
          if (current != null) _relay(current, data);
          continue;
        }
        if (data is! String || data.length > _maxMessage ~/ 2) break;
        final message = jsonDecode(data);
        if (message is! Json) break;
        if (current == null) {
          device = _hello(ws, from, message);
          if (device == null) break;
        } else {
          final now = DateTime.now();
          current.tokens = min(250, current.tokens + now.difference(current.refilled).inMilliseconds / 20) - 1;
          current.refilled = now;
          if (current.tokens < 0) break;
          _handle(current, message);
        }
      }
    } catch (_) {
      // Mensagem inválida ou ligação cortada.
    }
    hello.cancel();
    unawaited(ws.close());
    final left = device;
    if (left == null || left.gone) return;
    left.gone = true;
    // Só os navegadores precisam de tolerância: cortam a ligação ao abrir o selector de ficheiros.
    if (left.instance == null) await Future<void>.delayed(_grace);
    if (_devices[left.id] != left) return;
    _devices.remove(left.id);
    _codes.removeWhere((_, c) => c.owner == left.id);
    _publish();
  }

  _Device? _hello(WebSocket ws, InternetAddress from, Json m) {
    final token = m['token'];
    if (m['t'] != 'hello' && m['t'] != null || token is! String || !RegExp(r'^[0-9a-f]{64}$').hasMatch(token)) return null;
    // O identificador público deriva do token, por isso ninguém pode assumir o de outro.
    final id = toHex(sha256.convert(utf8.encode(token)).bytes.sublist(0, 16));
    final old = _devices[id];
    if (old == null && _devices.length >= _maxDevices) return null;
    if (old != null && !old.gone) {
      old.gone = true;
      unawaited(old.ws.close(4001));
    }
    final name = _clean(m['name'], 40);
    final kind = m['kind'], other = m['instance'];
    final device = _Device(
      id: id,
      name: name.isEmpty ? 'Dispositivo' : name,
      kind: kind == 'phone' || kind == 'tablet' ? kind as String : 'computer',
      os: _clean(m['os'], 24),
      instance: other is String && RegExp(r'^[0-9a-f]{32}$').hasMatch(other) ? other : null,
      epoch: ++_epoch,
      ws: ws,
      address: from,
      visible: m['visible'] == true,
      pairs: old?.pairs ?? {},
    );
    _devices[id] = device;
    device
      ..send({
        't': 'welcome',
        'id': id,
        'iceServers': const <Object>[],
        'relayMaxBytes': 1 << 50,
        'shareOrigin': null,
        'instance': instance,
      })
      ..send({'t': 'peers', 'peers': const <Object>[]});
    _publish();
    return device;
  }

  void _handle(_Device d, Json m) {
    switch (m['t']) {
      case 'update':
        final name = _clean(m['name'], 40);
        if (name.isNotEmpty) d.name = name;
        d.visible = m['visible'] == true;
        _publish();
      case 'code-create':
        _codes.removeWhere((_, c) => c.owner == d.id);
        String code;
        do {
          code = _random.nextInt(1000000).toString().padLeft(6, '0');
        } while (_codes.containsKey(code));
        _codes[code] = (owner: d.id, expires: DateTime.now().add(_codeTtl));
        d.send({'t': 'code', 'code': code, 'ttlMs': _codeTtl.inMilliseconds});
      case 'code-join':
        _join(d, '${m['code']}');
      case 'signal':
        final target = _devices[m['to']];
        if (target != null && _canReach(d, target)) {
          target.send({'t': 'signal', 'from': d.id, 'data': m['data']});
        } else {
          d.error('peer-unavailable', _clean(m['to'], 32));
        }
    }
  }

  void _join(_Device d, String code) {
    final now = DateTime.now();
    _attempts.removeWhere((_, a) => a.reset.isBefore(now));
    _codes.removeWhere((_, c) => c.expires.isBefore(now));
    final tries = _attempts[d.address.address] ?? (count: 0, reset: now.add(const Duration(minutes: 1)));
    if (tries.count >= _joinAttemptsPerMinute) return d.error('rate-limited');
    final owner = _devices[_codes[code]?.owner];
    if (owner == null || owner.gone) {
      _attempts[d.address.address] = (count: tries.count + 1, reset: tries.reset);
      return d.error('code-invalid');
    }
    if (owner == d) return d.error('code-own');
    _codes.remove(code); // cada código serve uma única vez
    for (final (a, b) in [(d, owner), (owner, d)]) {
      a.pairs.add(b.id);
      if (a.pairs.length > _maxPairs) a.pairs.remove(a.pairs.first);
      a.send({'t': 'paired', 'peer': b.info});
    }
    _publish();
  }

  bool _canReach(_Device a, _Device b) =>
      a != b && ((a.visible && b.visible) || (a.pairs.contains(b.id) && b.pairs.contains(a.id)));

  /// Reencaminha um bloco já cifrado de ponta a ponta. A janela do protocolo limita o que fica em memória.
  void _relay(_Device from, Uint8List frame) {
    if (frame.length <= 16) return;
    final target = _devices[toHex(Uint8List.sublistView(frame, 0, 16))];
    if (target == null || target.gone || !_canReach(from, target)) return;
    target.ws.add(Uint8List.fromList(frame)..setAll(0, fromHex(from.id)));
  }

  void _publish() {
    for (final d in _devices.values) {
      final peers = [
        for (final p in _devices.values)
          if (_canReach(d, p)) p.info,
      ];
      final text = jsonEncode(peers);
      if (text == d.lastPeers) continue;
      d
        ..lastPeers = text
        ..send({'t': 'peers', 'peers': peers});
    }
  }
}
