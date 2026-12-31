String baseName(String path) => path.split('/').last;

String countFiles(int n) => n == 1 ? '1 ficheiro' : '$n ficheiros';

String formatBytes(num n) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  var value = n.toDouble();
  var i = 0;
  while (value >= 1000 && i < units.length - 1) {
    value /= 1000;
    i++;
  }
  final text = i < 2 ? value.round().toString() : value.toStringAsFixed(1).replaceFirst(RegExp(r'\.0$'), '');
  return '${text.replaceFirst('.', ',')} ${units[i]}';
}

/// Endereço e código contidos no QR Code da versão web (`http://192.168.1.20:8787/#c=123456`).
({Uri server, String code})? parseQr(String text) {
  final uri = Uri.tryParse(text.trim());
  final code = uri == null ? null : RegExp(r'^c=(\d{6})$').firstMatch(uri.fragment)?.group(1);
  final server = code == null ? null : parseServer(text.trim());
  return server == null ? null : (server: server, code: code!);
}

final _host = RegExp(r'^([a-z0-9]([a-z0-9.-]*[a-z0-9])?|[0-9a-f:]+)$');

/// Aceita "192.168.1.20:8787", "drop.exemplo.co.mz" ou um endereço completo.
Uri? parseServer(String text) {
  var value = text.trim();
  if (value.isEmpty) return null;
  if (!value.contains('://')) {
    final local = RegExp(r'^(localhost|\d{1,3}(\.\d{1,3}){3})(:|/|$)').hasMatch(value) || value.contains('.local');
    value = '${local ? 'http' : 'https'}://$value';
  }
  final uri = Uri.tryParse(value);
  if (uri == null || !_host.hasMatch(uri.host) || (uri.scheme != 'http' && uri.scheme != 'https')) return null;
  return Uri(scheme: uri.scheme, host: uri.host, port: uri.hasPort ? uri.port : null);
}
