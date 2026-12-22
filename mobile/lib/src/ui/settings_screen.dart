// Phone settings.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import '../rules.dart';
import '../settings.dart';
import 'about_screen.dart';

/// Names of the formats as printed on the labels; not translated.
const formatLabels = {
  'qr': 'QR',
  'ean13': 'EAN-13',
  'ean8': 'EAN-8',
  'upca': 'UPC-A',
  'upce': 'UPC-E',
  'code128': 'Code 128',
  'code39': 'Code 39',
  'itf': 'ITF',
  'datamatrix': 'Data Matrix',
  'code93': 'Code 93',
  'codabar': 'Codabar',
  'pdf417': 'PDF417',
  'aztec': 'Aztec',
};

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key, required this.app});

  final AppState app;

  /// A shorter time deletes scans at once, so it is asked about first.
  Future<void> _setRetention(BuildContext context, int days) async {
    final s = app.settings;
    final before = s.retentionDays;
    if (days != 0 && (before == 0 || days < before)) {
      final l = L.of(context);
      final ok = await showDialog<bool>(
        context: context,
        builder: (ctx) => AlertDialog(
          content: Text(l.retentionConfirm(days)),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(l.cancel)),
            FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(l.ok)),
          ],
        ),
      );
      if (!(ok ?? false)) return;
    }
    await s.set('retention_days', days);
    await app.applyRetention();
  }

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
          const Divider(),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Text(l.scanningSection, style: Theme.of(context).textTheme.titleSmall),
          ),
          ListTile(
            title: Text(l.defaultMode),
            trailing: DropdownButton<String>(
              value: s.scanMode,
              items: [
                DropdownMenuItem(value: 'single', child: Text(l.modeSingle)),
                DropdownMenuItem(value: 'burst', child: Text(l.modeBurst)),
              ],
              onChanged: (v) => s.set('scan_mode', v),
            ),
          ),
          ListTile(
            title: Text(l.duplicateGuard),
            subtitle: DropdownButton<DuplicateMode>(
              isExpanded: true,
              value: s.duplicateMode,
              items: [
                DropdownMenuItem(
                    value: DuplicateMode.afterLeavingFrame, child: Text(l.duplicateGuardLeaving)),
                DropdownMenuItem(
                    value: DuplicateMode.neverInBatch, child: Text(l.duplicateGuardBatch)),
                DropdownMenuItem(
                    value: DuplicateMode.cooldown, child: Text(l.duplicateGuardCooldown)),
              ],
              onChanged: (v) => s.set('duplicate_mode', v),
            ),
          ),
          if (s.duplicateMode == DuplicateMode.cooldown)
            ListTile(
              title: Text(l.duplicateCooldownSeconds),
              trailing: DropdownButton<int>(
                value: s.duplicateCooldownS,
                items: [
                  for (final n in {1, 2, 3, 5, 10, 20, 30, 60, s.duplicateCooldownS}.toList()..sort())
                    DropdownMenuItem(value: n, child: Text('$n')),
                ],
                onChanged: (v) => s.set('duplicate_cooldown_s', v),
              ),
            ),
          ListTile(
            title: Text(l.graceWindow),
            subtitle: Text(l.graceHelp),
            trailing: DropdownButton<int>(
              value: s.graceS,
              items: [
                for (final n in {0, 5, 10, 20, 30, 60, s.graceS}.toList()..sort())
                  DropdownMenuItem(value: n, child: Text(l.seconds(n))),
              ],
              onChanged: (v) => s.set('grace_s', v),
            ),
          ),
          ExpansionTile(
            title: Text(l.formatsTitle),
            subtitle: Text(l.formatsHelp),
            children: [
              for (final f in allFormats)
                CheckboxListTile(
                  title: Text(formatLabels[f] ?? f),
                  value: s.formats.contains(f),
                  // The last enabled format cannot be switched off.
                  onChanged: s.formats.contains(f) && s.formats.length == 1
                      ? null
                      : (on) => s.set('formats', [
                            for (final x in allFormats)
                              if (x == f ? (on ?? false) : s.formats.contains(x)) x,
                          ]),
                ),
            ],
          ),
          const Divider(),
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
            child: Text(l.historySection, style: Theme.of(context).textTheme.titleSmall),
          ),
          ListTile(
            title: Text(l.retention),
            subtitle: DropdownButton<int>(
              key: const ValueKey('retention'),
              isExpanded: true,
              value: s.retentionDays,
              items: [
                for (final n in retentionChoices)
                  DropdownMenuItem(
                      value: n, child: Text(n == 0 ? l.retentionForever : l.retentionDays(n))),
              ],
              onChanged: (v) => _setRetention(context, v!),
            ),
          ),
          ListTile(
            title: Text(l.csvSeparator),
            subtitle: DropdownButton<String>(
              isExpanded: true,
              value: s.csvSeparator,
              items: [
                DropdownMenuItem(value: 'system', child: Text(l.separatorByLanguage)),
                DropdownMenuItem(value: 'comma', child: Text(l.separatorComma)),
                DropdownMenuItem(value: 'semicolon', child: Text(l.separatorSemicolon)),
              ],
              onChanged: (v) => s.set('csv_separator', v),
            ),
          ),
          SwitchListTile(
            title: Text(l.formulaGuard),
            subtitle: Text(l.formulaGuardHelp),
            value: s.csvGuard,
            onChanged: (v) => s.set('csv_guard', v),
          ),
          const Divider(),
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
