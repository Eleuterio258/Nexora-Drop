import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import 'core/client.dart';
import 'platform/files.dart';
import 'platform/rtc.dart';
import 'platform/settings.dart';
import 'ui/home.dart';
import 'ui/theme.dart';

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  LicenseRegistry.addLicense(() async* {
    yield LicenseEntryWithLineBreaks(['Gabarito'], await rootBundle.loadString('assets/fonts/OFL.txt'));
  });
  final view = binding.platformDispatcher.views.first;
  final settings = await Settings.load();
  final client = DropClient(
    profile: settings.profile(tablet: view.physicalSize.shortestSide / view.devicePixelRatio >= 600),
    store: await openStore(),
    directFactory: RtcChannel.new,
    // O ecrã apagado suspende a app a meio da transferência.
    onBusy: (busy) => unawaited(WakelockPlus.toggle(enable: busy)),
  );
  await settings.saveProfile(client.profile);
  unawaited(client.open(_webPage));
  final server = settings.server;
  if (server != null) client.useServer(server);
  runApp(NexoraDropApp(client: client, settings: settings));
}

/// Página para quem não tem a app. Vai para `assets/web` com `npm run build:mobile`.
Future<Uint8List?> _webPage(String path) async {
  try {
    final data = await rootBundle.load('assets/web/$path');
    return Uint8List.sublistView(data);
  } on FlutterError {
    return null;
  }
}

class NexoraDropApp extends StatelessWidget {
  final DropClient client;
  final Settings settings;
  const NexoraDropApp({super.key, required this.client, required this.settings});

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Nexora Drop',
    debugShowCheckedModeBanner: false,
    theme: nexoraTheme(Brightness.light),
    darkTheme: nexoraTheme(Brightness.dark),
    home: HomePage(client: client, settings: settings),
  );
}
