// Root widget: theme, language and the first screen.

import 'package:material_ui/material_ui.dart';

import '../l10n/app_localizations.dart';
import 'app_state.dart';
import 'ui/scanner_screen.dart';
import 'ui/theme.dart';
import 'ui/welcome_screen.dart';

/// The app's own texts, then those of Material, Cupertino and the widgets library: without
/// the Cupertino ones, iOS has no text selection menu in Spanish.
const appLocalizationsDelegates = <LocalizationsDelegate<dynamic>>[
  L.delegate,
  ...GlobalMaterialLocalizations.delegates,
];

class BeepBridgeApp extends StatelessWidget {
  const BeepBridgeApp({super.key, required this.app, this.camera = true});

  final AppState app;
  final bool camera;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: Listenable.merge([app, app.settings]),
      builder: (context, _) {
        final s = app.settings;
        return MaterialApp(
          onGenerateTitle: (c) => L.of(c).appTitle,
          theme: buildTheme(Brightness.light),
          darkTheme: buildTheme(Brightness.dark),
          themeMode: switch (s.theme) {
            'light' => ThemeMode.light,
            'dark' => ThemeMode.dark,
            _ => ThemeMode.system,
          },
          locale: s.language == 'system' ? null : Locale(s.language),
          supportedLocales: L.supportedLocales,
          localizationsDelegates: appLocalizationsDelegates,
          // Shows the PC list itself when no PC is paired.
          home: s.welcomed ? ScannerScreen(app: app, camera: camera) : WelcomeScreen(app: app),
        );
      },
    );
  }
}
