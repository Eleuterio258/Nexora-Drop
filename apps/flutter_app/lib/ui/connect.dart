import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../core/client.dart';
import '../core/text.dart';
import 'theme.dart';

Future<void> showConnect(
  BuildContext context,
  DropClient client, {
  required Future<void> Function() onScan,
}) async {
  await client.refreshAddress();
  client.showCode();
  if (!context.mounted) return;
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) => _ConnectSheet(client: client, onScan: onScan),
  );
  client.hideCode();
}

class _ConnectSheet extends StatefulWidget {
  final DropClient client;
  final Future<void> Function() onScan;
  const _ConnectSheet({required this.client, required this.onScan});

  @override
  State<_ConnectSheet> createState() => _ConnectSheetState();
}

class _ConnectSheetState extends State<_ConnectSheet> {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  void _join() {
    if (_code.text.length != 6) return;
    widget.client.joinCode(_code.text);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final c = NexoraColors.of(context);
    final text = Theme.of(context).textTheme;
    return ListenableBuilder(
      listenable: widget.client,
      builder: (context, _) {
        final code = widget.client.code;
        final origin = widget.client.codeOrigin;
        return SingleChildScrollView(
          padding: EdgeInsets.fromLTRB(20, 24, 20, 24 + MediaQuery.viewInsetsOf(context).bottom),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('Ligar outro dispositivo', style: text.titleLarge),
              const SizedBox(height: 16),
              FilledButton(
                onPressed: () {
                  Navigator.pop(context);
                  widget.onScan();
                },
                child: const Text('Digitalizar QR Code'),
              ),
              const SizedBox(height: 20),
              Row(
                children: [
                  Expanded(
                    child: TextField(
                      controller: _code,
                      keyboardType: TextInputType.number,
                      inputFormatters: [FilteringTextInputFormatter.digitsOnly, LengthLimitingTextInputFormatter(6)],
                      decoration: const InputDecoration(labelText: 'Código do outro dispositivo'),
                      onChanged: (_) => setState(() {}),
                      onSubmitted: (_) => _join(),
                    ),
                  ),
                  const SizedBox(width: 10),
                  OutlinedButton(onPressed: _code.text.length == 6 ? _join : null, child: const Text('Ligar')),
                ],
              ),
              const SizedBox(height: 28),
              Text('Ou mostre este ao outro', style: text.titleMedium),
              const SizedBox(height: 4),
              Text(
                origin == null
                    ? 'Este dispositivo não está numa rede Wi-Fi. Ligue-o à do outro, ou ligue o outro ao seu ponto de acesso.'
                    : 'Serve para a app e para a câmara: sem a app instalada, abre a página no navegador.',
                style: TextStyle(color: c.soft),
              ),
              const SizedBox(height: 12),
              if (origin != null) Row(
                children: [
                  if (code != null)
                    QrImageView(
                      data: '$origin/#c=$code',
                      size: 148,
                      backgroundColor: Colors.white,
                      padding: const EdgeInsets.all(14),
                      semanticsLabel: 'QR Code de ligação',
                      eyeStyle: const QrEyeStyle(eyeShape: QrEyeShape.square, color: Color(0xff131f4a)),
                      dataModuleStyle: const QrDataModuleStyle(
                        dataModuleShape: QrDataModuleShape.square,
                        color: Color(0xff131f4a),
                      ),
                    )
                  else
                    Container(width: 148, height: 148, color: c.line),
                  const SizedBox(width: 16),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        FittedBox(
                          child: Text(
                            code == null ? '––– –––' : '${code.substring(0, 3)} ${code.substring(3)}',
                            style: text.headlineLarge!.copyWith(
                              fontSize: 38,
                              fontFeatures: const [FontFeature.tabularFigures()],
                            ),
                          ),
                        ),
                        Text('em $origin', style: TextStyle(color: c.soft)),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 20),
              Wrap(
                spacing: 20,
                children: [
                  TextButton(
                    style: TextButton.styleFrom(padding: EdgeInsets.zero),
                    onPressed: () async {
                      final address = await askServer(
                        context,
                        title: 'Endereço do outro dispositivo',
                        help: 'É o endereço que aparece por baixo do código, no outro ecrã.',
                      );
                      if (address == null) return;
                      widget.client.connectTo(address);
                      if (context.mounted) Navigator.pop(context);
                    },
                    child: const Text('Escrever o endereço'),
                  ),
                  if (widget.client.server != null)
                    TextButton(
                      style: TextButton.styleFrom(padding: EdgeInsets.zero),
                      onPressed: () {
                        widget.client
                          ..useServer(null)
                          ..onServerChanged?.call(null);
                      },
                      child: Text('Deixar de usar ${widget.client.server!.host}'),
                    ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }
}

Future<String?> askName(BuildContext context, String current) => showDialog<String>(
  context: context,
  builder: (_) => _TextDialog(
    title: 'Nome deste dispositivo',
    initial: current,
    action: 'Guardar',
    maxLength: 40,
    parse: (text) => text.trim().isEmpty ? null : text.trim(),
    problem: 'Escreva um nome.',
  ),
);

Future<Uri?> askServer(BuildContext context, {required String title, required String help}) => showDialog<Uri>(
  context: context,
  builder: (_) => _TextDialog(
    title: title,
    initial: '',
    hint: '192.168.1.20:8787',
    help: help,
    action: 'Ligar',
    keyboard: TextInputType.url,
    parse: parseServer,
    problem: 'Esse endereço não é válido. Exemplo: 192.168.1.20:8787',
  ),
);

class _TextDialog<T extends Object> extends StatefulWidget {
  final String title, initial, action, problem;
  final String? hint, help;
  final int? maxLength;
  final TextInputType? keyboard;
  final T? Function(String) parse;
  const _TextDialog({
    required this.title,
    required this.initial,
    required this.action,
    required this.parse,
    required this.problem,
    this.hint,
    this.help,
    this.maxLength,
    this.keyboard,
  });

  @override
  State<_TextDialog<T>> createState() => _TextDialogState<T>();
}

class _TextDialogState<T extends Object> extends State<_TextDialog<T>> {
  late final _field = TextEditingController(text: widget.initial);
  String? _error;

  @override
  void dispose() {
    _field.dispose();
    super.dispose();
  }

  void _submit() {
    final value = widget.parse(_field.text);
    value == null ? setState(() => _error = widget.problem) : Navigator.pop(context, value);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    backgroundColor: NexoraColors.of(context).surface,
    title: Text(widget.title),
    content: TextField(
      controller: _field,
      autofocus: true,
      autocorrect: false,
      maxLength: widget.maxLength,
      keyboardType: widget.keyboard,
      decoration: InputDecoration(
        hintText: widget.hint,
        helperText: widget.help,
        helperMaxLines: 3,
        errorText: _error,
        errorMaxLines: 3,
        counterText: '',
      ),
      onSubmitted: (_) => _submit(),
    ),
    actions: [
      TextButton(onPressed: () => Navigator.pop(context), child: const Text('Cancelar')),
      FilledButton(onPressed: _submit, child: Text(widget.action)),
    ],
  );
}

typedef QrTarget = ({Uri server, String code});

Future<QrTarget?> scanQr(BuildContext context) =>
    Navigator.of(context).push<QrTarget>(MaterialPageRoute(fullscreenDialog: true, builder: (_) => const _ScanPage()));

class _ScanPage extends StatefulWidget {
  const _ScanPage();
  @override
  State<_ScanPage> createState() => _ScanPageState();
}

class _ScanPageState extends State<_ScanPage> {
  bool _done = false;
  bool _other = false;

  void _detected(BarcodeCapture capture) {
    if (_done) return;
    for (final barcode in capture.barcodes) {
      final target = parseQr(barcode.rawValue ?? '');
      if (target != null) {
        _done = true;
        return Navigator.pop(context, target);
      }
    }
    if (capture.barcodes.isNotEmpty && !_other) setState(() => _other = true);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('Digitalizar QR Code')),
    body: SafeArea(
      child: Padding(
        padding: const EdgeInsets.fromLTRB(20, 8, 20, 20),
        child: Column(
          children: [
            Text(
              _other
                  ? 'Esse QR Code não é do Nexora Drop.'
                  : 'Aponte ao QR Code que aparece no Nexora Drop do outro dispositivo.',
              style: Theme.of(context).textTheme.bodyLarge,
            ),
            const SizedBox(height: 16),
            Expanded(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(12),
                child: MobileScanner(
                  onDetect: _detected,
                  errorBuilder: (context, error) => ColoredBox(
                    color: NexoraColors.of(context).surface,
                    child: Center(
                      child: Padding(
                        padding: const EdgeInsets.all(24),
                        child: Text(
                          error.errorCode == MobileScannerErrorCode.permissionDenied
                              ? 'A câmara está bloqueada. Autorize-a nas definições do telemóvel, ou volte atrás e escreva o endereço e o código.'
                              : 'Não foi possível abrir a câmara. Volte atrás e escreva o endereço e o código.',
                          textAlign: TextAlign.center,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
