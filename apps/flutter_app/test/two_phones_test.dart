import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:nexora_drop/core/client.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/store.dart';

/// Duas apps, sem computador nem servidor. Os testes correm pelo caminho cifrado do ponto de
/// encontro; a ligação WebRTC precisa de um dispositivo e é testada em `interop.dart`.
void main() {
  late Directory temp;
  final clients = <DropClient>[];
  final notices = <String>[];

  Future<DropClient> app(String name, int port, {bool visible = true}) async {
    final client = DropClient(
      profile: Profile(name: name, visible: visible, kind: 'phone', os: 'Android'),
      store: FolderStore(
        label: 'teste',
        root: () async => Directory('${temp.path}/$name'),
        temp: () async => Directory('${temp.path}/$name.part'),
      ),
    );
    client.notices.listen((n) => notices.add(n.text));
    clients.add(client);
    await client.open((path) async => path == 'index.html' ? utf8.encode('página') : null, port: port, discover: false);
    return client;
  }

  Future<void> until(bool Function() ready, String what) async {
    final limit = DateTime.now().add(const Duration(seconds: 20));
    while (!ready()) {
      if (DateTime.now().isAfter(limit)) fail('$what $notices');
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
  }

  Uri at(DropClient c) => Uri(scheme: 'http', host: '127.0.0.1', port: c.port);

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('nexora-');
    notices.clear();
  });
  tearDown(() async {
    for (final c in clients) {
      c.dispose();
    }
    clients.clear();
    await Future<void>.delayed(const Duration(milliseconds: 100));
    await temp.delete(recursive: true);
  });

  Future<void> exchange(DropClient from, DropClient to, int size) async {
    final data = Uint8List.fromList([for (var i = 0; i < size; i++) i * 7 % 253]);
    from.send(from.peers.single, [Outbound(FileMeta('foto.jpg', size, 'image/jpeg'), () => Stream.value(data))]);
    final sent = from.transfers.first;
    await until(() => to.request != null, 'o pedido não chegou');
    final received = to.request!;
    expect(received.words, sent.words);
    to.accept(received);
    await until(() => !sent.running && !received.running, 'não terminou');
    expect((sent.state, received.state), (TransferState.done, TransferState.done), reason: '${sent.error} ${received.error}');
    expect(await File(received.files.single.saved!.location).readAsBytes(), data);
  }

  test('dois telemóveis trocam ficheiros nos dois sentidos', () async {
    final a = await app('Ana', 38787), b = await app('Bruno', 38797);
    // Ligam-se um ao outro ao mesmo tempo: tem de sobrar uma só ligação.
    a.connectTo(at(b));
    b.connectTo(at(a));
    await until(() => a.peers.isNotEmpty && b.peers.isNotEmpty, 'não se encontraram');
    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(a.peers.map((p) => p.name), ['Bruno']);
    expect(b.peers.map((p) => p.name), ['Ana']);
    await exchange(a, b, 3000000);
    await exchange(b, a, 3000000);
    await exchange(a, b, 0);
    b.updateProfile(visible: false);
    await until(() => a.peers.isEmpty, 'continua visível');
  });

  test('três telemóveis vêem-se todos', () async {
    final all = [await app('Ana', 38807), await app('Bruno', 38817), await app('Carla', 38827)];
    for (final x in all) {
      for (final y in all) {
        if (x.instance.compareTo(y.instance) < 0) x.connectTo(at(y));
      }
    }
    await until(() => all.every((c) => c.peers.length == 2), 'faltam dispositivos');
    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(all[0].peers.map((p) => p.name), ['Bruno', 'Carla']);
    expect(all[2].peers.map((p) => p.name), ['Ana', 'Bruno']);
  });

  test('o QR Code liga dispositivos ocultos', () async {
    final a = await app('Ana', 38837, visible: false), b = await app('Bruno', 38847, visible: false);
    await until(() => a.codeOrigin != null || a.port != null, 'sem porta');
    a.showCode();
    await until(() => a.code != null, 'sem código');
    b.connectTo(at(a), code: a.code);
    await until(() => a.peers.length == 1 && b.peers.length == 1, 'não se ligaram');
    await exchange(b, a, 100000);
    b.joinCode('000000');
    await until(() => notices.any((n) => n.contains('não existe')), 'sem aviso');
    expect(notices.where((n) => n.contains('não existe')), hasLength(1));
  });

  test('avisa quando o endereço está errado ou é o próprio', () async {
    final a = await app('Ana', 38857);
    a.connectTo(Uri.parse('http://localhost:${a.port}'));
    await until(() => notices.any((n) => n.contains('deste dispositivo')), 'sem aviso');
    a.connectTo(Uri.parse('http://127.0.0.1:1'));
    await until(() => notices.any((n) => n.contains('Não foi possível ligar a')), 'sem aviso');
  });

  test('serve a página web só à rede local e a pedidos por IP', () async {
    final a = await app('Ana', 38867);
    Future<(int, String)> get(String path, {String? host, String? origin}) async {
      final http = HttpClient();
      final request = await http.get('127.0.0.1', a.port!, path);
      if (host != null) request.headers.set('host', host);
      if (origin != null) request.headers.set('origin', origin);
      final response = await request.close();
      final body = await utf8.decodeStream(response);
      http.close();
      return (response.statusCode, body);
    }

    expect(await get('/'), (200, 'página'));
    expect((await get('/nada')).$1, 404);
    expect((await get('/', host: 'site.example')).$1, 403);
    expect((await get('/ws', origin: 'http://site.example')).$1, 403);
  });
}
