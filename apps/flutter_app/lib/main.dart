import 'package:flutter/material.dart';

void main() => runApp(const NexoraDropApp());

class NexoraDropApp extends StatelessWidget {
  const NexoraDropApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'Nexora Drop',
        theme: ThemeData(colorSchemeSeed: const Color(0xFF2563EB), useMaterial3: true),
        home: const HomePage(),
      );
}

class HomePage extends StatelessWidget {
  const HomePage({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
        appBar: AppBar(title: const Text('Nexora Drop')),
        body: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  const Icon(Icons.devices_rounded, size: 76),
                  const SizedBox(height: 20),
                  Text('Send files. Simply.', style: Theme.of(context).textTheme.headlineMedium),
                  const SizedBox(height: 8),
                  const Text('Connect devices and transfer files securely.'),
                  const SizedBox(height: 28),
                  FilledButton.icon(
                    onPressed: () => ScaffoldMessenger.of(context).showSnackBar(
                      const SnackBar(content: Text('File picking will be enabled in the next MVP phase.')),
                    ),
                    icon: const Icon(Icons.upload_file),
                    label: const Text('Select files'),
                  ),
                  const SizedBox(height: 12),
                  OutlinedButton.icon(
                    onPressed: () {},
                    icon: const Icon(Icons.qr_code_scanner),
                    label: const Text('Connect with QR code'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
}
