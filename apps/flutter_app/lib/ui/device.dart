import 'package:material_ui/material_ui.dart';

import '../core/client.dart';
import '../core/signaling.dart';
import 'theme.dart';

/// O próprio ecrã desenhado enche-se à medida que os ficheiros passam.
class DeviceTile extends StatelessWidget {
  final Peer peer;
  final Transfer? transfer;
  final bool ready;
  final VoidCallback onTap;
  const DeviceTile({super.key, required this.peer, required this.transfer, required this.ready, required this.onTap});

  String get _label => switch (transfer?.state) {
    TransferState.connecting => 'A ligar…',
    TransferState.waiting => transfer!.sending ? 'À espera de resposta' : 'Quer enviar',
    TransferState.active => '${(transfer!.fraction * 100).floor()}%',
    _ => ready ? 'Enviar aqui' : 'Enviar',
  };

  @override
  Widget build(BuildContext context) {
    final c = NexoraColors.of(context);
    final active = transfer?.state == TransferState.active;
    final computer = peer.kind == 'computer';
    final size = switch (peer.kind) {
      'computer' => const Size(224, 144),
      'tablet' => const Size(148, 196),
      _ => const Size(98, 188),
    };
    final still = MediaQuery.disableAnimationsOf(context);
    final screen = Container(
      width: size.width,
      height: size.height,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: ready ? Color.alphaBlend(c.mango.withValues(alpha: 0.28), c.surface) : c.surface,
        border: Border.all(color: c.ink, width: 5, strokeAlign: BorderSide.strokeAlignOutside),
        borderRadius: computer
            ? const BorderRadius.vertical(top: Radius.circular(6))
            : BorderRadius.circular(peer.kind == 'tablet' ? 12 : 14),
      ),
      child: Stack(
        alignment: Alignment.center,
        children: [
          Align(
            alignment: Alignment.bottomCenter,
            child: AnimatedContainer(
              duration: still ? Duration.zero : const Duration(milliseconds: 250),
              height: active ? size.height * transfer!.fraction : 0,
              width: double.infinity,
              color: c.mango,
            ),
          ),
          Padding(
            padding: const EdgeInsets.all(8),
            child: Text(
              _label,
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: active ? 32 : 17,
                height: 1.2,
                fontVariations: weight600,
                fontWeight: FontWeight.w600,
                color: active || ready ? c.ink : c.blue,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
    return Semantics(
      button: true,
      label: '${peer.name}, ${peer.os}. $_label',
      excludeSemantics: true,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(16),
        child: Padding(
          padding: const EdgeInsets.all(8),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Padding(padding: const EdgeInsets.fromLTRB(5, 5, 5, 5), child: screen),
              if (computer)
                Container(
                  width: size.width + 46,
                  height: 12,
                  decoration: BoxDecoration(
                    color: c.ink,
                    borderRadius: const BorderRadius.vertical(bottom: Radius.circular(10), top: Radius.circular(2)),
                  ),
                ),
              const SizedBox(height: 10),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 240),
                child: Text(peer.name, textAlign: TextAlign.center, style: Theme.of(context).textTheme.titleMedium),
              ),
              Text(peer.os, style: TextStyle(color: c.soft)),
            ],
          ),
        ),
      ),
    );
  }
}
