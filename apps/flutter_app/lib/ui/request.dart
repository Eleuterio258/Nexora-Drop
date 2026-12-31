import 'package:material_ui/material_ui.dart';

import '../core/client.dart';
import '../core/text.dart';
import 'theme.dart';

const _shown = 4;

/// Pergunta se aceita. Fecha-se sozinho se o outro lado desistir.
Future<void> showRequest(BuildContext context, DropClient client, Transfer t) async {
  final answer = await showModalBottomSheet<bool>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (_) => _RequestSheet(client: client, transfer: t),
  );
  if (t.state != TransferState.waiting || !client.transfers.contains(t)) return;
  answer == true ? client.accept(t) : client.reject(t);
}

class _RequestSheet extends StatefulWidget {
  final DropClient client;
  final Transfer transfer;
  const _RequestSheet({required this.client, required this.transfer});

  @override
  State<_RequestSheet> createState() => _RequestSheetState();
}

class _RequestSheetState extends State<_RequestSheet> {
  Transfer get t => widget.transfer;
  bool _closing = false;

  @override
  void initState() {
    super.initState();
    widget.client.addListener(_check);
  }

  @override
  void dispose() {
    widget.client.removeListener(_check);
    super.dispose();
  }

  void _check() {
    if (widget.client.transfers.contains(t) && t.state == TransferState.waiting) return;
    _answer(null);
  }

  void _answer(bool? value) {
    if (_closing || !mounted) return;
    _closing = true;
    Navigator.pop(context, value);
  }

  @override
  Widget build(BuildContext context) {
    final c = NexoraColors.of(context);
    final soft = TextStyle(color: c.soft);
    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(20, 24, 20, 24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            '${t.peer.name} quer enviar-lhe ${countFiles(t.files.length)}',
            style: Theme.of(context).textTheme.titleLarge,
          ),
          const SizedBox(height: 16),
          Divider(height: 2, thickness: 2, color: c.line),
          const SizedBox(height: 8),
          for (final f in t.files.take(_shown))
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 3),
              child: Row(
                children: [
                  Expanded(child: Text(f.meta.path)),
                  const SizedBox(width: 12),
                  Text(formatBytes(f.meta.size), style: soft),
                ],
              ),
            ),
          if (t.files.length > _shown)
            Text('e mais ${countFiles(t.files.length - _shown)}, ${formatBytes(t.total)} no total', style: soft),
          const SizedBox(height: 8),
          Divider(height: 2, thickness: 2, color: c.line),
          const SizedBox(height: 14),
          Text.rich(
            TextSpan(
              text: 'Se o outro ecrã mostrar as mesmas palavras, a ligação é segura: ',
              style: soft,
              children: [
                TextSpan(
                  text: t.words.join(', '),
                  style: TextStyle(color: c.ink, fontVariations: weight600, fontWeight: FontWeight.w600),
                ),
              ],
            ),
          ),
          const SizedBox(height: 20),
          FilledButton(onPressed: () => _answer(true), child: const Text('Aceitar')),
          const SizedBox(height: 10),
          OutlinedButton(onPressed: () => _answer(false), child: const Text('Recusar')),
        ],
      ),
    );
  }
}
