import 'dart:io';
import 'dart:math';

import 'package:shared_preferences/shared_preferences.dart';

import '../core/client.dart';
import '../core/text.dart';

const _birds = [
  'Garça', 'Flamingo', 'Andorinha', 'Pelicano', 'Coruja', 'Tucano', 'Gaivota', 'Canário', //
  'Falcão', 'Pardal', 'Cegonha', 'Papagaio', 'Rola', 'Íbis', 'Melro', 'Poupa',
];

/// Servidor incluído na compilação: `--dart-define=NEXORA_SERVER=https://drop.exemplo.co.mz`.
const _builtInServer = String.fromEnvironment('NEXORA_SERVER');

class Settings {
  final SharedPreferencesWithCache _store;
  Settings._(this._store);

  static Future<Settings> load() async => Settings._(
    await SharedPreferencesWithCache.create(cacheOptions: const SharedPreferencesWithCacheOptions()),
  );

  Uri? get server => parseServer(_store.getString('server') ?? _builtInServer);
  Future<void> setServer(Uri? value) => _store.setString('server', value == null ? '' : '$value');

  Profile profile({required bool tablet}) {
    final name = _store.getString('name') ?? _birds[Random.secure().nextInt(_birds.length)];
    return Profile(
      name: name,
      visible: _store.getBool('visible') ?? true,
      kind: tablet ? 'tablet' : 'phone',
      os: Platform.isIOS ? (tablet ? 'iPad' : 'iPhone') : 'Android',
    );
  }

  Future<void> saveProfile(Profile p) async {
    await _store.setString('name', p.name);
    await _store.setBool('visible', p.visible);
  }
}
