import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'interop.dart';

/// Corre com `npm run test:interop` na raiz do repositório.
void main() {
  final server = Platform.environment['NEXORA_INTEROP'];
  test(
    'troca ficheiros com o navegador pelo servidor intermédio',
    () => runInterop(Uri.parse(server!), null, expectedTransport: 'relay'),
    skip: server == null ? 'precisa de NEXORA_INTEROP' : false,
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
