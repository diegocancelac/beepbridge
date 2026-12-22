// Phone settings, stored in the `kv` table.

import 'dart:io';

import 'package:flutter/foundation.dart';

import 'rules.dart';
import 'store.dart';

/// Formats enabled by default (SPEC §9.1).
const defaultFormats = [
  'qr',
  'ean13',
  'ean8',
  'upca',
  'upce',
  'code128',
  'code39',
  'itf',
  'datamatrix',
];

/// Every format the scanner can be asked for, in the order the settings list them.
const allFormats = [...defaultFormats, 'code93', 'codabar', 'pdf417', 'aztec'];

/// How long the history can be set to be kept, in days; 0 is forever.
const retentionChoices = [0, 30, 90];

/// Parses the stored comma separated list. Unknown names are dropped; an empty or unreadable
/// list gives the defaults, because a scanner that reads nothing is never what was meant.
List<String> parseFormats(String? stored) {
  if (stored == null || stored.isEmpty) return List.of(defaultFormats);
  final wanted = stored.split(',').toSet();
  final out = [for (final f in allFormats) if (wanted.contains(f)) f];
  return out.isEmpty ? List.of(defaultFormats) : out;
}

class Settings extends ChangeNotifier {
  Settings(this._store);

  final Store _store;

  String language = 'system';
  String theme = 'system';
  bool sound = true;
  bool vibration = true;
  bool keepScreenOn = true;
  bool welcomed = false;

  /// `single` or `burst`: the mode the scanner opens in (SPEC §9.1).
  String scanMode = 'single';
  DuplicateMode duplicateMode = DuplicateMode.afterLeavingFrame;
  int duplicateCooldownS = 5;

  /// Seconds a scan held by the phone may wait and still be sent again by itself after a
  /// short drop (SPEC §6.6 rule 2). 0 turns it off: everything held becomes backlog.
  int graceS = 10;

  /// Days the history is kept; 0 keeps it until the user clears it (SPEC §10.2).
  int retentionDays = 0;

  /// `system` (by language), `comma` or `semicolon`, for exported files (SPEC §10.3).
  String csvSeparator = 'system';

  /// Keep a spreadsheet from reading an exported value as a formula.
  bool csvGuard = true;

  /// Enabled barcode formats, by the names the scanner screen maps (`scanFormatNames`).
  List<String> formats = List.of(defaultFormats);
  String? activePc;
  String phoneName = Platform.isIOS ? 'iPhone' : 'Android';

  /// An unreadable value keeps everything: it must never delete by mistake.
  static int _retention(int? days) => retentionChoices.contains(days) ? days! : 0;

  static String _separator(String? value) =>
      value == 'comma' || value == 'semicolon' ? value! : 'system';

  /// The separator of an export for an app shown in [languageCode].
  String separatorFor(String languageCode) => switch (csvSeparator) {
        'comma' => ',',
        'semicolon' => ';',
        _ => languageCode == 'es' ? ';' : ',',
      };

  Future<void> load() async {
    final m = await _store.readSettings();
    language = m['language'] ?? language;
    theme = m['theme'] ?? theme;
    sound = (m['sound'] ?? 'true') == 'true';
    vibration = (m['vibration'] ?? 'true') == 'true';
    keepScreenOn = (m['keep_screen_on'] ?? 'true') == 'true';
    welcomed = (m['welcomed'] ?? 'false') == 'true';
    scanMode = m['scan_mode'] == 'burst' ? 'burst' : 'single';
    duplicateMode = DuplicateMode.parse(m['duplicate_mode']);
    duplicateCooldownS = (int.tryParse(m['duplicate_cooldown_s'] ?? '') ?? 5).clamp(1, 600);
    formats = parseFormats(m['formats']);
    graceS = (int.tryParse(m['grace_s'] ?? '') ?? 10).clamp(0, 60);
    retentionDays = _retention(int.tryParse(m['retention_days'] ?? ''));
    csvSeparator = _separator(m['csv_separator']);
    csvGuard = (m['csv_guard'] ?? 'true') == 'true';
    final a = m['active_pc'];
    activePc = (a == null || a.isEmpty) ? null : a;
    phoneName = m['phone_name'] ?? phoneName;
    notifyListeners();
  }

  Future<void> set(String key, Object? value) async {
    switch (key) {
      case 'language':
        language = value! as String;
      case 'theme':
        theme = value! as String;
      case 'sound':
        sound = value! as bool;
      case 'vibration':
        vibration = value! as bool;
      case 'keep_screen_on':
        keepScreenOn = value! as bool;
      case 'welcomed':
        welcomed = value! as bool;
      case 'active_pc':
        activePc = value as String?;
      case 'phone_name':
        phoneName = value! as String;
      case 'scan_mode':
        scanMode = value == 'burst' ? 'burst' : 'single';
      case 'duplicate_mode':
        duplicateMode = value! as DuplicateMode;
        value = duplicateMode.id;
      case 'duplicate_cooldown_s':
        duplicateCooldownS = (value! as int).clamp(1, 600);
        value = duplicateCooldownS;
      case 'grace_s':
        graceS = (value! as int).clamp(0, 60);
        value = graceS;
      case 'retention_days':
        retentionDays = _retention(value as int?);
        value = retentionDays;
      case 'csv_separator':
        csvSeparator = _separator(value as String?);
        value = csvSeparator;
      case 'csv_guard':
        csvGuard = value! as bool;
      case 'formats':
        formats = parseFormats((value! as List<String>).join(','));
        value = formats.join(',');
    }
    await _store.writeSetting(key, '${value ?? ''}');
    notifyListeners();
  }
}
