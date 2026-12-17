// Phone settings.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import 'about_screen.dart';

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key, required this.app});

  final AppState app;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = app.settings;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) => Scaffold(
        appBar: AppBar(title: Text(l.settingsTitle)),
        body: ListView(children: [
          ListTile(
            title: Text(l.language),
            trailing: DropdownButton<String>(
              value: s.language,
              items: [
                DropdownMenuItem(value: 'system', child: Text(l.system)),
                const DropdownMenuItem(value: 'en', child: Text('English')),
                const DropdownMenuItem(value: 'es', child: Text('Español')),
              ],
              onChanged: (v) => s.set('language', v),
            ),
          ),
          ListTile(
            title: Text(l.theme),
            trailing: DropdownButton<String>(
              value: s.theme,
              items: [
                DropdownMenuItem(value: 'system', child: Text(l.system)),
                DropdownMenuItem(value: 'light', child: Text(l.themeLight)),
                DropdownMenuItem(value: 'dark', child: Text(l.themeDark)),
              ],
              onChanged: (v) => s.set('theme', v),
            ),
          ),
          SwitchListTile(
            title: Text(l.sound),
            value: s.sound,
            onChanged: (v) => s.set('sound', v),
          ),
          SwitchListTile(
            title: Text(l.vibration),
            subtitle: Text(l.soundHelp),
            value: s.vibration,
            onChanged: (v) => s.set('vibration', v),
          ),
          SwitchListTile(
            title: Text(l.keepScreenOn),
            value: s.keepScreenOn,
            onChanged: (v) => s.set('keep_screen_on', v),
          ),
          ListTile(
            title: Text(l.phoneName),
            subtitle: Text(s.phoneName),
            trailing: const Icon(Icons.edit),
            onTap: () async {
              final ctrl = TextEditingController(text: s.phoneName);
              final v = await showDialog<String>(
                context: context,
                builder: (ctx) => AlertDialog(
                  title: Text(l.phoneName),
                  content: TextField(controller: ctrl, maxLength: 64, autofocus: true),
                  actions: [
                    TextButton(onPressed: () => Navigator.pop(ctx), child: Text(l.cancel)),
                    FilledButton(onPressed: () => Navigator.pop(ctx, ctrl.text), child: Text(l.save)),
                  ],
                ),
              );
              if (v != null && v.trim().isNotEmpty) await s.set('phone_name', v.trim());
            },
          ),
          const Divider(),
          ListTile(
            leading: const Icon(Icons.info_outline),
            title: Text(l.about),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.of(context)
                .push(MaterialPageRoute<void>(builder: (_) => const AboutScreen())),
          ),
        ]),
      ),
    );
  }
}
