import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../core/client.dart';
import '../core/signaling.dart';
import '../core/text.dart';
import '../platform/files.dart' as files;
import '../platform/settings.dart';
import 'connect.dart';
import 'device.dart';
import 'request.dart';
import 'theme.dart';
import 'transfers.dart';

class HomePage extends StatefulWidget {
  final DropClient client;
  final Settings settings;
  const HomePage({super.key, required this.client, required this.settings});

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  DropClient get client => widget.client;
  final List<Outbound> _tray = [];
  late final AppLifecycleListener _lifecycle;
  late final StreamSubscription<Notice> _notices;
  bool _picking = false;
  bool _asking = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: client.wake);
    _notices = client.notices.listen((n) => _say(n.text, error: n.error));
    client.addListener(_onChange);
    files.onShared(_takeShared);
    unawaited(_takeShared());
  }

  @override
  void dispose() {
    client.removeListener(_onChange);
    unawaited(_notices.cancel());
    _lifecycle.dispose();
    super.dispose();
  }

  void _say(String text, {bool error = false}) {
    if (!mounted) return;
    final c = NexoraColors.of(context);
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          duration: const Duration(seconds: 6),
          backgroundColor: error ? c.danger : null,
          content: Text(text, style: error ? TextStyle(color: c.onBlue) : null),
        ),
      );
  }

  void _onChange() {
    final request = client.request;
    if (request == null || _asking) return;
    _asking = true;
    // O estado pode mudar a meio de uma construção.
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted || request.state != TransferState.waiting) {
        _asking = false;
        return;
      }
      await showRequest(context, client, request);
      _asking = false;
      if (mounted) _onChange();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  Future<void> _takeShared() async {
    try {
      final shared = await files.takeShared();
      if (mounted && shared.isNotEmpty) setState(() => _tray.addAll(shared));
    } catch (_) {
      _say('Não foi possível abrir os ficheiros partilhados.', error: true);
    }
  }

  /// Com um dispositivo indicado, os ficheiros seguem logo para ele.
  Future<void> _choose({Peer? peer, bool media = false}) async {
    if (_picking) return;
    _picking = true;
    try {
      final picked = await files.pickFiles(media: media);
      if (!mounted || picked.isEmpty) return;
      peer == null ? setState(() => _tray.addAll(picked)) : client.send(peer, picked);
    } catch (_) {
      _say('Não foi possível abrir esses ficheiros. Escolha outros.', error: true);
    } finally {
      _picking = false;
    }
  }

  Future<void> _chooseFor(Peer? peer) async {
    final media = await showModalBottomSheet<bool>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const SizedBox(height: 8),
            ListTile(
              minTileHeight: 60,
              leading: const Icon(Icons.photo_library_outlined),
              title: const Text('Fotografias e vídeos'),
              onTap: () => Navigator.pop(context, true),
            ),
            ListTile(
              minTileHeight: 60,
              leading: const Icon(Icons.folder_outlined),
              title: const Text('Ficheiros'),
              onTap: () => Navigator.pop(context, false),
            ),
            const SizedBox(height: 8),
          ],
        ),
      ),
    );
    if (media != null) await _choose(peer: peer, media: media);
  }

  void _tapped(Peer peer) {
    if (_tray.isEmpty) {
      unawaited(_chooseFor(peer));
      return;
    }
    client.send(peer, [..._tray]);
    setState(_tray.clear);
  }

  Future<void> _scan() async {
    final found = await scanQr(context);
    if (found == null) return;
    await _useServer(found.server);
    client.joinCode(found.code);
  }

  Future<void> _useServer(Uri server) async {
    client.connectTo(server);
    await widget.settings.setServer(server);
  }

  Future<void> _rename() async {
    final name = await askName(context, client.profile.name);
    if (name == null) return;
    client.updateProfile(name: name);
    await widget.settings.saveProfile(client.profile);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: client,
    builder: (context, _) => Scaffold(
      body: SafeArea(
        bottom: false,
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 760),
            child: ListView(
              padding: const EdgeInsets.fromLTRB(20, 12, 20, 32),
              children: [
                _header(context),
                const SizedBox(height: 24),
                Text(_title, style: Theme.of(context).textTheme.headlineLarge),
                ..._body(context),
                const SizedBox(height: 32),
                TransferList(client: client, say: _say),
              ],
            ),
          ),
        ),
      ),
      bottomNavigationBar: client.server == null ? null : _actions(context),
    ),
  );

  String get _title {
    if (client.server == null) return 'Abra o Nexora Drop no computador';
    if (client.peers.isEmpty) return 'Ligue outro dispositivo';
    return _tray.isEmpty ? 'Toque num dispositivo para lhe enviar ficheiros' : 'Escolha quem recebe';
  }

  Widget _header(BuildContext context) {
    final c = NexoraColors.of(context);
    return Row(
      children: [
        Expanded(
          child: Align(
            alignment: Alignment.centerLeft,
            child: TextButton.icon(
              style: TextButton.styleFrom(foregroundColor: c.ink, padding: const EdgeInsets.only(right: 12)),
              onPressed: _rename,
              iconAlignment: IconAlignment.end,
              icon: Icon(Icons.edit_outlined, size: 20, color: c.blue, semanticLabel: 'Mudar o nome'),
              label: Text(client.profile.name, overflow: TextOverflow.ellipsis),
            ),
          ),
        ),
        Text(client.profile.visible ? 'Visível' : 'Oculto', style: TextStyle(color: c.soft)),
        const SizedBox(width: 8),
        Semantics(
          label: 'Visível na rede',
          child: Switch(
            value: client.profile.visible,
            onChanged: (v) {
              client.updateProfile(visible: v);
              unawaited(widget.settings.saveProfile(client.profile));
            },
          ),
        ),
      ],
    );
  }

  List<Widget> _body(BuildContext context) {
    final c = NexoraColors.of(context);
    final soft = TextStyle(color: c.soft, fontSize: 18);
    if (client.server == null) {
      return [
        const SizedBox(height: 12),
        Text('Depois digitalize o QR Code que aparece no ecrã do computador. Só é preciso da primeira vez.', style: soft),
        const SizedBox(height: 24),
        FilledButton(onPressed: _scan, child: const Text('Digitalizar QR Code')),
        const SizedBox(height: 10),
        OutlinedButton(
          onPressed: () async {
            final server = await askServer(context, null);
            if (server != null) await _useServer(server);
          },
          child: const Text('Escrever o endereço'),
        ),
      ];
    }
    return [
      if (!client.online) ...[
        const SizedBox(height: 12),
        Text(
          'Sem ligação a ${client.server!.authority}. Confirme que o servidor está ligado e que está na mesma rede.',
          style: TextStyle(color: c.danger),
        ),
      ],
      if (client.peers.isEmpty && client.online) ...[
        const SizedBox(height: 12),
        Text(
          client.profile.visible
              ? 'Quem estiver na mesma rede aparece aqui sozinho. Noutra rede, use o QR Code ou o código de ligação.'
              : 'Está oculto na rede. Torne-se visível, ou use o QR Code ou o código de ligação.',
          style: soft,
        ),
      ],
      const SizedBox(height: 24),
      Wrap(
        alignment: WrapAlignment.center,
        crossAxisAlignment: WrapCrossAlignment.end,
        spacing: 16,
        runSpacing: 20,
        children: [
          for (final peer in client.peers)
            DeviceTile(
              key: ValueKey(peer.id),
              peer: peer,
              transfer: client.transfers.where((t) => t.peer.id == peer.id && t.running).firstOrNull,
              ready: _tray.isNotEmpty,
              onTap: () => _tapped(peer),
            ),
        ],
      ),
      if (_tray.isNotEmpty) ...[
        const SizedBox(height: 20),
        Row(
          children: [
            Expanded(
              child: Text(
                '${countFiles(_tray.length)} para enviar, ${formatBytes(_tray.fold<int>(0, (n, f) => n + f.meta.size))}',
              ),
            ),
            TextButton(onPressed: () => setState(_tray.clear), child: const Text('Limpar')),
          ],
        ),
      ],
    ];
  }

  Widget _actions(BuildContext context) {
    const padding = ButtonStyle(padding: WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: 8, vertical: 10)));
    final choose = FilledButton(
      style: padding,
      onPressed: () => _chooseFor(null),
      child: Text(_tray.isEmpty ? 'Escolher ficheiros' : 'Juntar ficheiros', textAlign: TextAlign.center),
    );
    final connect = OutlinedButton(
      style: padding,
      onPressed: () => showConnect(context, client, onScan: _scan, onServer: _useServer),
      child: const Text('Ligar dispositivo', textAlign: TextAlign.center),
    );
    final largeText = MediaQuery.textScalerOf(context).scale(1) > 1.3;
    return Material(
      color: NexoraColors.of(context).surface,
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(20, 12, 20, 12),
          child: largeText
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [choose, const SizedBox(height: 8), connect],
                )
              : Row(children: [Expanded(child: choose), const SizedBox(width: 10), Expanded(child: connect)]),
        ),
      ),
    );
  }
}
