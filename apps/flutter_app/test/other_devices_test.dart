import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:nexora_drop/core/blake3.dart';
import 'package:nexora_drop/core/client.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/store.dart';

/// A app com o computador em Rust e com um navegador que abre a página a partir dela.
/// Corre com `npm run test:interop`, depois de `cargo build --example echo -p web_host`.
void main() {
  final skip = Platform.environment['NEXORA_INTEROP'] == null ? 'corre com npm run test:interop' : false;
  final echo = Platform.environment['NEXORA_ECHO_BIN'] ?? '../../target/debug/examples/echo';
  late Directory temp;
  late DropClient client;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('nexora-');
    client = DropClient(
      profile: Profile(name: 'Telemóvel', visible: true, kind: 'phone', os: 'Android'),
      store: FolderStore(
        label: 'teste',
        root: () async => Directory('${temp.path}/out'),
        temp: () async => Directory('${temp.path}/part'),
      ),
    );
    await client.open((path) async {
      final file = File('../web/dist/$path');
      return await file.exists() ? file.readAsBytes() : null;
    }, port: 18791, discover: false);
  });
  tearDown(() async {
    client.dispose();
    await temp.delete(recursive: true);
  });

  Future<void> until(bool Function() ready, String what) async {
    final limit = DateTime.now().add(const Duration(seconds: 30));
    while (!ready()) {
      if (DateTime.now().isAfter(limit)) fail(what);
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
  }

  Future<void> exchangeWithComputer() async {
    await until(() => client.peers.isNotEmpty, 'o computador não apareceu');
    expect(client.peers.single.name, 'Computador Rust');
    for (final size in [0, 70000, 20000000]) {
      final data = Uint8List.fromList([for (var i = 0; i < size; i++) i * 11 % 251]);
      final started = DateTime.now();
      client.send(client.peers.single, [Outbound(FileMeta('f$size.bin', size, ''), () => Stream.value(data))]);
      final sent = client.transfers.first;
      await until(() => client.request != null, 'não devolveu: ${sent.state} ${sent.error}');
      final back = client.request!;
      client.accept(back);
      await until(() => !back.running, 'não terminou');
      expect((sent.state, back.state), (TransferState.done, TransferState.done), reason: '${sent.error} ${back.error}');
      final hasher = Blake3();
      await File(back.files.single.saved!.location).openRead().forEach(hasher.add);
      expect(hasher.digest(), Blake3.hash(data));
      expect(DateTime.now().difference(started), lessThan(const Duration(seconds: 7)), reason: 'esperou pelo WebRTC');
    }
  }

  Future<void> withComputer(Map<String, String> environment, Future<void> Function() run) async {
    final process = await Process.start(echo, const [], environment: {'PORT': '18792', ...environment});
    try {
      await process.stdout.transform(utf8.decoder).firstWhere((line) => line.contains('porta'));
      await run();
    } finally {
      process.kill();
      await process.exitCode;
    }
  }

  test('telemóvel liga-se ao computador', skip: skip, timeout: const Timeout(Duration(minutes: 2)), () {
    return withComputer({}, () async {
      client.connectTo(Uri.parse('http://127.0.0.1:18792'));
      await exchangeWithComputer();
    });
  });

  test('computador liga-se ao telemóvel', skip: skip, timeout: const Timeout(Duration(minutes: 2)), () {
    return withComputer({'CONNECT': '127.0.0.1:18791'}, exchangeWithComputer);
  });

  test('navegador abre a página do telemóvel', skip: skip, timeout: const Timeout(Duration(minutes: 2)), () async {
    final returned = <int>{};
    client.addListener(() {
      final request = client.request;
      if (request != null) scheduleMicrotask(() => client.accept(request));
      for (final t in [...client.transfers]) {
        if (t.sending || t.state != TransferState.done || !returned.add(t.key)) continue;
        scheduleMicrotask(() {
          client.send(t.peer, [
            for (final f in t.files) Outbound(f.meta, () => File(f.saved!.location).openRead()),
          ]);
        });
      }
    });
    final result = await Process.run('node', ['../web/test/phone.mjs', 'http://127.0.0.1:18791/']);
    expect(result.exitCode, 0, reason: '${result.stdout}${result.stderr}');
  });
}
