import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:nexora_drop/core/blake3.dart';
import 'package:nexora_drop/core/client.dart';
import 'package:nexora_drop/core/link.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/store.dart';

/// Troca ficheiros com um navegador real. O outro lado é `apps/web/test/interop.mjs`, que aceita
/// tudo e devolve cada ficheiro recebido depois de o nome (o BLAKE3 do conteúdo) ser confirmado.
Future<void> runInterop(Uri server, DirectFactory? direct, {required String expectedTransport}) async {
  final temp = await Directory.systemTemp.createTemp('nexora-');
  final random = Random();
  Outbound file(int size, {String folder = ''}) {
    final data = Uint8List(size);
    for (var i = 0; i < size; i += 97) {
      data[i] = random.nextInt(256);
    }
    return Outbound(
      FileMeta('$folder${Blake3.hash(data)}.bin', size, 'application/octet-stream'),
      // Blocos de tamanho irregular, como os que o sistema entrega.
      () => Stream.fromIterable([for (var i = 0; i < size; i += 100001) Uint8List.sublistView(data, i, min(size, i + 100001))]),
    );
  }

  final roles = <bool>{};
  for (var round = 0; roles.length < 2; round++) {
    expect(round, lessThan(15), reason: 'os identificadores nunca trocaram de ordem');
    final client = DropClient(
      profile: Profile(name: 'App $round', visible: true, kind: 'phone', os: 'Android'),
      store: FolderStore(
        label: 'teste',
        root: () async => Directory('${temp.path}/out'),
        temp: () async => Directory('${temp.path}/part'),
      ),
      directFactory: direct,
    )..connectTo(server);

    Future<void> until(bool Function() ready, String what) async {
      final limit = DateTime.now().add(const Duration(seconds: 40));
      while (!ready()) {
        if (DateTime.now().isAfter(limit)) {
          fail('$what. ${[for (final t in client.transfers) '${t.sending ? 'envio' : 'recepção'} ${t.state.name} ${t.bytes}/${t.total} ${t.error ?? ''}']}');
        }
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
    }

    await until(() => client.peers.any((p) => p.name == 'Navegador'), 'o navegador não apareceu');
    final browser = client.peers.firstWhere((p) => p.name == 'Navegador');
    roles.add(client.selfId.compareTo(browser.id) < 0);

    Future<void> echo(List<Outbound> files) async {
      final before = client.transfers.length;
      client.send(browser, files);
      final sent = client.transfers.first;
      await until(() => !sent.running, 'o envio não terminou');
      expect(sent.state, TransferState.done, reason: sent.error);
      expect(sent.transport, expectedTransport);
      await until(() => client.request != null, 'o navegador não devolveu os ficheiros');
      final back = client.request!;
      expect(back.words, sent.words);
      client.accept(back);
      await until(() => !back.running, 'a recepção não terminou');
      expect(back.state, TransferState.done, reason: back.error);
      expect(back.files.length, files.length);
      for (final f in back.files) {
        final hasher = Blake3();
        await File(f.saved!.location).openRead().forEach(hasher.add);
        expect('${hasher.digest()}.bin', f.meta.path.split('/').last);
      }
      expect(client.transfers.length, before + 2);
    }

    await echo([file(20000000)]);
    await echo([file(0, folder: 'pasta/'), file(1, folder: 'pasta/sub/'), file(chunkBytes), file(300000)]);

    // Cancelar a meio não estraga a ligação.
    client.send(browser, [file(60000000)]);
    final doomed = client.transfers.first;
    await until(() => doomed.bytes > 0, 'o envio a cancelar não começou');
    client.cancel(doomed);
    expect(doomed.state, TransferState.cancelled);
    await echo([file(9000000)]);

    client.dispose();
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(await Directory('${temp.path}/part').list().isEmpty, isTrue, reason: 'ficaram ficheiros temporários');
  }
  await temp.delete(recursive: true);
}
