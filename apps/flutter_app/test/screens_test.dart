import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nexora_drop/core/client.dart';
import 'package:nexora_drop/core/protocol.dart';
import 'package:nexora_drop/core/signaling.dart';
import 'package:nexora_drop/core/store.dart';
import 'package:nexora_drop/main.dart';
import 'package:nexora_drop/platform/settings.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

const _pc = Peer(id: 'a', name: 'Escritório', kind: 'computer', os: 'Windows', epoch: 1);
const _phone = Peer(id: 'b', name: 'Telefone da Ana', kind: 'phone', os: 'iPhone', epoch: 1);

/// Regista o que os ecrãs pedem, sem rede.
class _FakeClient extends DropClient {
  final accepted = <Transfer>[], rejected = <Transfer>[];
  _FakeClient()
    : super(
        profile: Profile(name: 'Garça', visible: true, kind: 'phone', os: 'Android'),
        store: FolderStore(
          label: 'Transferências, pasta Nexora Drop',
          root: () async => Directory.systemTemp,
          temp: () async => Directory.systemTemp,
        ),
      );
  void refresh() => notifyListeners();
  void ready({List<Peer> peers = const [_pc, _phone]}) {
    address = Uri.parse('http://192.168.1.20:8787');
    this.peers = peers;
  }

  @override
  void accept(Transfer t) {
    accepted.add(t);
    t.state = TransferState.active;
    notifyListeners();
  }

  @override
  void reject(Transfer t) {
    rejected.add(t);
    dismiss(t);
  }

  @override
  void showCode() => code = '381012';

  @override
  Future<void> refreshAddress() async {}
}

Transfer _transfer(int key, Peer peer, bool sending, TransferState state, List<(String, int)> files, {double progress = 0}) {
  final t = Transfer(key, peer, sending, [for (final (n, s) in files) TransferFile(FileMeta(n, s, ''))], state)
    ..words = const ['olho', 'fogo', 'banco', 'mesa']
    ..transport = 'direct';
  t.bytes = (t.total * progress).round();
  if (progress > 0) t.speed = 18.4e6;
  return t;
}

void main() {
  late _FakeClient client;
  setUpAll(() async {
    for (final (family, path) in [('Gabarito', 'assets/fonts/Gabarito.ttf'), ('MaterialIcons', _icons())]) {
      final bytes = File(path).readAsBytesSync();
      await (FontLoader(family)..addFont(Future.value(ByteData.sublistView(bytes)))).load();
    }
  });
  setUp(() {
    SharedPreferencesAsyncPlatform.instance = InMemorySharedPreferencesAsync.empty();
    client = _FakeClient();
  });

  Future<void> show(WidgetTester tester, {Size size = const Size(390, 844), double scale = 1, bool dark = false}) async {
    tester.view.devicePixelRatio = 2;
    tester.view.physicalSize = size * 2;
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    tester.platformDispatcher.platformBrightnessTestValue = dark ? Brightness.dark : Brightness.light;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final settings = await Settings.load();
    await tester.pumpWidget(RepaintBoundary(child: NexoraDropApp(client: client, settings: settings)));
    await tester.pumpAndSettle();
  }

  /// Com SHOTS=pasta, guarda a imagem do ecrã.
  Future<void> shot(WidgetTester tester, String name) async {
    final dir = Platform.environment['SHOTS'];
    if (dir == null) return;
    final boundary = tester.firstRenderObject<RenderRepaintBoundary>(find.byType(RepaintBoundary).first);
    await tester.runAsync(() async {
      final image = await boundary.toImage(pixelRatio: 2);
      final png = await image.toByteData(format: ui.ImageByteFormat.png);
      File('$dir/$name.png').writeAsBytesSync(png!.buffer.asUint8List());
    });
  }

  testWidgets('primeira abertura não pede servidor; aceita um endereço escrito', (tester) async {
    client.ready(peers: const []);
    await show(tester);
    expect(find.text('Abra o Nexora Drop no outro dispositivo'), findsOneWidget);
    await shot(tester, 'app-inicio');
    await tester.tap(find.text('Ligar dispositivo'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Escrever o endereço'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'não é');
    await tester.tap(find.text('Ligar').last);
    await tester.pumpAndSettle();
    expect(find.textContaining('não é válido'), findsOneWidget);
  });

  testWidgets('mostra dispositivos, progresso e resultado', (tester) async {
    client.ready();
    client.transfers.addAll([
      _transfer(1, _pc, true, TransferState.active, [('Vídeo do casamento.mp4', 840000000)], progress: 0.62),
      _transfer(2, _phone, false, TransferState.done, [('praia.jpg', 4200000), ('serra.jpg', 3900000)]),
    ]);
    await show(tester);
    expect(find.text('62%'), findsOneWidget);
    expect(find.textContaining('Guardado em Transferências'), findsOneWidget);
    await shot(tester, 'app-transferencia');
  });

  testWidgets('pergunta antes de receber, um pedido de cada vez', (tester) async {
    client.ready();
    await show(tester);
    final first = _transfer(1, _pc, false, TransferState.waiting, [for (var i = 1; i < 8; i++) ('Relatório $i.pdf', 1200000)]);
    final second = _transfer(2, _phone, false, TransferState.waiting, [('nota.txt', 12)]);
    client.transfers.insertAll(0, [second, first]);
    client.refresh();
    await tester.pumpAndSettle();
    expect(find.text('Escritório quer enviar-lhe 7 ficheiros'), findsOneWidget);
    expect(find.textContaining('olho, fogo, banco, mesa', findRichText: true), findsOneWidget);
    await shot(tester, 'app-pedido');
    await tester.tap(find.text('Aceitar'));
    await tester.pumpAndSettle();
    expect(client.accepted, [first]);
    expect(find.text('Telefone da Ana quer enviar-lhe 1 ficheiro'), findsOneWidget);
    await tester.tap(find.text('Recusar'));
    await tester.pumpAndSettle();
    expect(client.rejected, [second]);
  });

  testWidgets('um pedido cancelado pelo outro lado fecha-se sozinho', (tester) async {
    client.ready();
    await show(tester);
    final t = _transfer(1, _pc, false, TransferState.waiting, [('nota.txt', 12)]);
    client.transfers.add(t);
    client.refresh();
    await tester.pumpAndSettle();
    client.dismiss(t);
    await tester.pumpAndSettle();
    expect(find.text('Aceitar'), findsNothing);
    expect(client.accepted, isEmpty);
    expect(client.rejected, isEmpty);
    expect(find.text('Escritório'), findsOneWidget);
  });

  testWidgets('ligar outro dispositivo, em modo escuro', (tester) async {
    client.ready();
    await show(tester, dark: true);
    await tester.tap(find.text('Ligar dispositivo'));
    await tester.pumpAndSettle();
    expect(find.text('381 012'), findsOneWidget);
    await shot(tester, 'app-ligar-escuro');
  });

  testWidgets('cabe num telemóvel pequeno com letra grande', (tester) async {
    client.ready();
    client.transfers.add(_transfer(1, _pc, true, TransferState.active, [('Vídeo do casamento.mp4', 840000000)], progress: 0.3));
    await show(tester, size: const Size(320, 568), scale: 1.8);
    await shot(tester, 'app-letra-grande');
    await tester.tap(find.text('Ligar dispositivo'));
    await tester.pumpAndSettle();
  });
}

String _icons() {
  final flutter = File(Platform.resolvedExecutable).parent.path.split('/bin/cache').first;
  return '$flutter/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf';
}
