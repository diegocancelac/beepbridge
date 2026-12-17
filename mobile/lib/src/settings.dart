// Phone settings, stored in the `kv` table.

import 'dart:io';

import 'package:flutter/foundation.dart';

import 'store.dart';

class Settings extends ChangeNotifier {
  Settings(this._store);

  final Store _store;

  String language = 'system';
  String theme = 'system';
  bool sound = true;
  bool vibration = true;
  bool keepScreenOn = true;
  bool welcomed = false;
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
    }
    await _store.writeSetting(key, '${value ?? ''}');
    notifyListeners();
  }
}
