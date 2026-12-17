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

  /// Enabled barcode formats, by the names the scanner screen maps (`scanFormatNames`).
  List<String> formats = List.of(defaultFormats);
  String? activePc;
  String phoneName = Platform.isIOS ? 'iPhone' : 'Android';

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
      case 'formats':
        formats = parseFormats((value! as List<String>).join(','));
        value = formats.join(',');
    }
    await _store.writeSetting(key, '${value ?? ''}');
    notifyListeners();
  }
}
