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

  /// A setting picked from a list. The list goes under the title: beside it, large text or a
  /// narrow screen leave the title no room.
  Widget _pick<T>(
    String title, {
    required T value,
    required Map<T, String> choices,
    required ValueChanged<T?> onChanged,
    String? help,
    Key? dropdownKey,
  }) =>
      ListTile(
        title: Text(title),
        subtitle: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          if (help != null) Text(help),
          DropdownButton<T>(
            key: dropdownKey,
            isExpanded: true,
            // As tall as its text needs, also on two lines.
            itemHeight: null,
            value: value,
            items: [
              for (final c in choices.entries)
                DropdownMenuItem(value: c.key, child: Text(c.value)),
            ],
            onChanged: onChanged,
          ),
        ]),
      );

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final s = app.settings;
    return ListenableBuilder(
      listenable: s,
      builder: (context, _) => Scaffold(
        appBar: AppBar(title: Text(l.settingsTitle)),
        body: ListView(children: [
          _pick(
            l.language,
            value: s.language,
            choices: {'system': l.system, 'en': 'English', 'es': 'Español'},
            onChanged: (v) => s.set('language', v),
          ),
          _pick(
            l.theme,
            value: s.theme,
            choices: {'system': l.system, 'light': l.themeLight, 'dark': l.themeDark},
            onChanged: (v) => s.set('theme', v),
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
          _pick(
            l.defaultMode,
            value: s.scanMode,
            choices: {'single': l.modeSingle, 'burst': l.modeBurst},
            onChanged: (v) => s.set('scan_mode', v),
          ),
          _pick(
            l.duplicateGuard,
            value: s.duplicateMode,
            choices: {
              DuplicateMode.afterLeavingFrame: l.duplicateGuardLeaving,
              DuplicateMode.neverInBatch: l.duplicateGuardBatch,
              DuplicateMode.cooldown: l.duplicateGuardCooldown,
            },
            onChanged: (v) => s.set('duplicate_mode', v),
          ),
          if (s.duplicateMode == DuplicateMode.cooldown)
            _pick(
              l.duplicateCooldownSeconds,
              value: s.duplicateCooldownS,
              choices: {
                for (final n in {1, 2, 3, 5, 10, 20, 30, 60, s.duplicateCooldownS}.toList()..sort())
                  n: '$n',
              },
              onChanged: (v) => s.set('duplicate_cooldown_s', v),
            ),
          _pick(
            l.graceWindow,
            help: l.graceHelp,
            value: s.graceS,
            choices: {
              for (final n in {0, 5, 10, 20, 30, 60, s.graceS}.toList()..sort()) n: l.seconds(n),
            },
            onChanged: (v) => s.set('grace_s', v),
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
          _pick(
            l.retention,
            dropdownKey: const ValueKey('retention'),
            value: s.retentionDays,
            choices: {
              for (final n in retentionChoices)
                n: n == 0 ? l.retentionForever : l.retentionDays(n),
            },
            onChanged: (v) => _setRetention(context, v!),
          ),
          _pick(
            l.csvSeparator,
            value: s.csvSeparator,
            choices: {
              'system': l.separatorByLanguage,
              'comma': l.separatorComma,
              'semicolon': l.separatorSemicolon,
            },
            onChanged: (v) => s.set('csv_separator', v),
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
