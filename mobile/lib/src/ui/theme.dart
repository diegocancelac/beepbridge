// Light and dark themes. Accent #B02C1F; amber #FBAF37 only for attention (SPEC §11.3).

import 'package:material_ui/material_ui.dart';

const accent = Color(0xFFB02C1F);
const amber = Color(0xFFFBAF37);

ThemeData buildTheme(Brightness b) {
  final scheme = ColorScheme.fromSeed(seedColor: accent, brightness: b).copyWith(
    primary: b == Brightness.light ? accent : const Color(0xFFFF8A7D),
  );
  return ThemeData(colorScheme: scheme, useMaterial3: true);
}

/// Colours for notices. Each notice also has an icon and text.
class Attention {
  static const pendingBg = amber;
  static const pendingFg = Color(0xFF2B1D00);

  static Color failedBg(BuildContext c) => Theme.of(c).colorScheme.error;
  static Color failedFg(BuildContext c) => Theme.of(c).colorScheme.onError;
}
