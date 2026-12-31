import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'hub.dart';

const _port = 48787;
const _every = Duration(seconds: 3);

final _virtual = RegExp(r'^(rmnet|ccmni|pdp_ip|tun|utun|ipsec|dummy|docker|veth|br-)', caseSensitive: false);

/// Endereços deste dispositivo em redes locais: Wi-Fi ou ponto de acesso. Exclui dados móveis e VPN.
Future<List<InternetAddress>> localAddresses() async {
  try {
    final interfaces = await NetworkInterface.list(type: InternetAddressType.IPv4);
    final wifi = RegExp(r'^(wlan|en0|ap|swlan|bridge)', caseSensitive: false);
    interfaces.sort((a, b) => (wifi.hasMatch(a.name) ? 0 : 1) - (wifi.hasMatch(b.name) ? 0 : 1));
    return [
      for (final i in interfaces)
        if (!_virtual.hasMatch(i.name))
          for (final a in i.addresses)
            if (isLocalAddress(a)) a,
    ];
  } on SocketException {
    return const [];
  }
}

/// Anuncia este dispositivo e avisa dos que aparecem. O mesmo formato de `crates/web_host/src/remote.rs`.
/// No iPhone, a Apple só deixa anunciar com uma autorização especial; sem ela, usa-se o QR Code.
class Discovery {
  final String instance;
  final int port;
  final void Function(String instance, Uri origin) onFound;
  RawDatagramSocket? _socket;
  Timer? _timer;
  bool _closed = false;

  Discovery({required this.instance, required this.port, required this.onFound}) {
    unawaited(_open());
    _timer = Timer.periodic(_every, (_) => unawaited(announce()));
  }

  Future<void> _open() async {
    try {
      final socket = await RawDatagramSocket.bind(InternetAddress.anyIPv4, _port, reuseAddress: true);
      if (_closed) return socket.close();
      _socket = socket..broadcastEnabled = true;
      socket.listen(
        (_) {
          for (var d = socket.receive(); d != null; d = socket.receive()) {
            _receive(d);
          }
        },
        onError: (Object _) => _reset(),
        onDone: _reset,
      );
      await announce();
    } on SocketException {
      _reset();
    }
  }

  /// O sistema pode fechar o socket com a app em segundo plano; o próximo anúncio volta a abri-lo.
  void _reset() {
    _socket?.close();
    _socket = null;
  }

  Future<void> announce() async {
    if (_closed) return;
    final socket = _socket;
    if (socket == null) return _open();
    final message = utf8.encode(jsonEncode({'app': 'nexora-drop', 'instance': instance, 'port': port}));
    final targets = {
      '255.255.255.255',
      // Quando o telemóvel é o ponto de acesso, o anúncio geral pode sair pela rede errada.
      for (final a in await localAddresses()) '${a.address.substring(0, a.address.lastIndexOf('.'))}.255',
    };
    for (final target in targets) {
      try {
        socket.send(message, InternetAddress(target), _port);
      } catch (_) {
        // Sem rede, ou sem autorização para anunciar.
      }
    }
  }

  void _receive(Datagram d) {
    try {
      final m = jsonDecode(utf8.decode(d.data));
      if (m is! Map || m['app'] != 'nexora-drop') return;
      final other = m['instance'], port = m['port'];
      if (other is! String || other.length != 32 || other == instance || port is! int || port < 1 || port > 65535) return;
      if (isLocalAddress(d.address)) onFound(other, Uri(scheme: 'http', host: d.address.address, port: port));
    } on FormatException {
      // Outra coisa qualquer nesta porta.
    }
  }

  void close() {
    _closed = true;
    _timer?.cancel();
    _socket?.close();
    _socket = null;
  }
}
