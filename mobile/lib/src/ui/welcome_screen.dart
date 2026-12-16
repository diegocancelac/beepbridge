// First run: what BeepBridge does and why it needs the camera.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';

class WelcomeScreen extends StatelessWidget {
  const WelcomeScreen({super.key, required this.app});

  final AppState app;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return Scaffold(
      body: SafeArea(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            const Spacer(),
            Icon(Icons.qr_code_scanner, size: 64, color: Theme.of(context).colorScheme.primary),
            const SizedBox(height: 24),
            Text(l.welcomeTitle, style: Theme.of(context).textTheme.headlineSmall),
            const SizedBox(height: 16),
            Text(l.welcomeBody),
            const SizedBox(height: 16),
            Row(children: [
              const Icon(Icons.photo_camera),
              const SizedBox(width: 12),
              Expanded(child: Text(l.welcomeCamera)),
            ]),
            const Spacer(),
            SizedBox(
              width: double.infinity,
              child: FilledButton(
                onPressed: () => app.settings.set('welcomed', true),
                child: Text(l.welcomeStart),
              ),
            ),
          ]),
        ),
      ),
    );
  }
}
