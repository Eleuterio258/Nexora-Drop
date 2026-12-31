import 'package:material_ui/material_ui.dart';

import '../core/client.dart';
import '../core/store.dart';
import '../core/text.dart';
import '../platform/files.dart' as files;
import 'theme.dart';

class TransferList extends StatelessWidget {
  final DropClient client;
  final void Function(String text, {bool error}) say;
  const TransferList({super.key, required this.client, required this.say});

  @override
  Widget build(BuildContext context) {
    final list = [
      for (final t in client.transfers)
        if (t.sending || t.state != TransferState.waiting) t,
    ];
    if (list.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text('Transferências', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: 10),
        for (final t in list) _Row(key: ValueKey(t.key), client: client, t: t, say: say),
      ],
    );
  }
}

class _Row extends StatelessWidget {
  final DropClient client;
  final Transfer t;
  final void Function(String text, {bool error}) say;
  const _Row({super.key, required this.client, required this.t, required this.say});

  String get _status => switch (t.state) {
    TransferState.connecting => 'A ligar…',
    TransferState.waiting => 'À espera que ${t.peer.name} aceite',
    TransferState.active => '${formatBytes(t.bytes)} de ${formatBytes(t.total)}$_pace',
    TransferState.done =>
      t.sending ? 'Entregue, ${formatBytes(t.total)}' : 'Guardado em ${client.store.label}. ${formatBytes(t.total)}',
    TransferState.rejected => '${t.peer.name} recusou',
    TransferState.cancelled => 'Cancelado',
    TransferState.failed => t.error ?? 'Não foi concluído',
  };

  String get _pace {
    if (t.speed <= 0) return '';
    final s = ((t.total - t.bytes) / t.speed).ceil();
    return ', ${formatBytes(t.speed)}/s, faltam ${s < 60 ? '$s s' : '${(s / 60).ceil()} min'}';
  }

  Future<void> _open(SavedFile file) async {
    if (!await files.openSaved(file)) say('Nenhuma aplicação deste telemóvel abre esse ficheiro.', error: true);
  }

  Future<void> _share(BuildContext context, List<SavedFile> saved) async {
    final box = context.findRenderObject()! as RenderBox;
    try {
      await files.shareSaved(saved, box.localToGlobal(Offset.zero) & box.size);
    } catch (_) {
      say('Não foi possível partilhar. Os ficheiros estão em ${client.store.label}.', error: true);
    }
  }

  @override
  Widget build(BuildContext context) {
    final c = NexoraColors.of(context);
    final what = t.files.length == 1 ? baseName(t.files.single.meta.path) : countFiles(t.files.length);
    final saved = [for (final f in t.files) ?f.saved];
    final strong = TextStyle(color: c.ink, fontVariations: weight600, fontWeight: FontWeight.w600);
    return Container(
      decoration: BoxDecoration(border: Border(top: BorderSide(color: c.line, width: 2))),
      padding: const EdgeInsets.symmetric(vertical: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text.rich(
            TextSpan(children: [TextSpan(text: what, style: strong), TextSpan(text: ' ${t.sending ? 'para' : 'de'} ${t.peer.name}')]),
          ),
          Text(
            _status,
            style: TextStyle(
              color: t.state == TransferState.failed ? c.danger : c.soft,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          if (t.running) ...[
            const SizedBox(height: 8),
            LinearProgressIndicator(
              value: t.state == TransferState.active ? t.fraction : 0,
              minHeight: 10,
              borderRadius: BorderRadius.circular(5),
              color: c.mango,
              backgroundColor: c.line,
              semanticsLabel: 'Progresso de $what',
            ),
            if (t.words.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text.rich(
                TextSpan(
                  text: '${t.transport == 'relay' ? 'Pelo servidor' : 'Ligação directa'}, cifrada. Palavras de segurança: ',
                  style: TextStyle(color: c.soft),
                  children: [TextSpan(text: t.words.join(', '), style: strong)],
                ),
              ),
            ],
          ],
          const SizedBox(height: 4),
          Wrap(
            spacing: 18,
            children: [
              if (t.running) _action('Cancelar', () => client.cancel(t)),
              if (saved.length == 1 && files.canOpenDirectly && saved.single.location.startsWith('content:'))
                _action('Abrir', () => _open(saved.single)),
              // No Android os ficheiros já estão nas Transferências, acessíveis a todas as aplicações.
              if (saved.isNotEmpty && !saved.first.location.startsWith('content:'))
                Builder(builder: (context) => _action('Partilhar', () => _share(context, saved))),
              if (t.sending &&
                  const [TransferState.failed, TransferState.cancelled, TransferState.rejected].contains(t.state))
                _action('Enviar de novo', () => client.retry(t)),
              if (!t.running) _action('Remover', () => client.dismiss(t)),
            ],
          ),
        ],
      ),
    );
  }

  Widget _action(String label, VoidCallback onPressed) => TextButton(
    style: TextButton.styleFrom(padding: EdgeInsets.zero, minimumSize: const Size(48, 48)),
    onPressed: onPressed,
    child: Text(label),
  );
}
