import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/licenses.dart';
import 'package:beepbridge/src/ui/about_screen.dart';
import 'package:flutter/foundation.dart' show LicenseRegistry;
import 'package:flutter/services.dart' show rootBundle;
import 'package:flutter_localizations/flutter_localizations.dart'
    show GlobalWidgetsLocalizations;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

Widget host(Widget home, {String locale = 'en'}) => MaterialApp(
  locale: Locale(locale),
  supportedLocales: L.supportedLocales,
  localizationsDelegates: const [
    L.delegate,
    ...GlobalMaterialLocalizations.delegates,
    GlobalWidgetsLocalizations.delegate,
  ],
  home: home,
);

void main() {
  testWidgets('shows version, licence, author and source, then the third-party entry', (
    tester,
  ) async {
    await tester.pumpWidget(host(const AboutScreen()));
    expect(find.text('Version $appVersion'), findsOneWidget);
    expect(find.text('GPL-3.0'), findsOneWidget);
    expect(find.text('Created by diegocancela.cc'), findsOneWidget);
    expect(find.text('Source code'), findsOneWidget);
    // The third-party entry is secondary: below the others.
    expect(
      tester.getTopLeft(find.text('Third-party licenses')).dy,
      greaterThan(tester.getTopLeft(find.text('Source code')).dy),
    );
  });

  testWidgets('is available in Spanish', (tester) async {
    await tester.pumpWidget(host(const AboutScreen(), locale: 'es'));
    expect(find.text('Versión $appVersion'), findsOneWidget);
    expect(find.text('Creado por diegocancela.cc'), findsOneWidget);
    expect(find.text('Código fuente'), findsOneWidget);
    expect(find.text('Licencias de terceros'), findsOneWidget);
  });

  testWidgets('the author and source entries open the right links', (tester) async {
    final opened = <Uri>[];
    await tester.pumpWidget(
      host(
        AboutScreen(
          openLink: (u) async {
            opened.add(u);
            return true;
          },
        ),
      ),
    );
    await tester.tap(find.text('Created by diegocancela.cc'));
    await tester.tap(find.text('Source code'));
    expect(opened, [
      Uri.parse('https://diegocancela.cc'),
      Uri.parse('https://github.com/diegocancelac/beepbridge'),
    ]);
  });

  testWidgets('tells the user when a link cannot be opened', (tester) async {
    await tester.pumpWidget(host(AboutScreen(openLink: (_) async => false)));
    await tester.tap(find.text('Source code'));
    await tester.pump();
    expect(find.text('Could not open the link.'), findsOneWidget);
  });

  testWidgets('third-party licenses open the standard licence page', (tester) async {
    await tester.pumpWidget(host(const AboutScreen()));
    await tester.tap(find.text('Third-party licenses'));
    await tester.pumpAndSettle();
    expect(find.byType(LicensePage), findsOneWidget);
  });

  group('Rust licences', () {
    test('the generated asset parses into entries with packages and text', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      final raw = await rootBundle.loadString(rustLicensesAsset);
      final entries = parseRustLicenses(raw);
      expect(entries, isNotEmpty);
      for (final e in entries) {
        expect(e.packages, isNotEmpty);
        expect(e.paragraphs.isNotEmpty, isTrue);
      }
      final names = {for (final e in entries) ...e.packages};
      // The crates that carry the protocol and the crypto must be listed.
      for (final crate in ['snow', 'spake2', 'flutter_rust_bridge']) {
        expect(names.any((n) => n.startsWith('$crate ')), isTrue, reason: crate);
      }
    });

    test('are added to the registry used by the licence page', () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      registerRustLicenses();
      final packages = <String>{};
      await for (final e in LicenseRegistry.licenses) {
        packages.addAll(e.packages);
      }
      expect(packages.any((p) => p.startsWith('snow ')), isTrue);
    });

    test('rejects data of another shape', () {
      expect(() => parseRustLicenses('{}'), throwsFormatException);
    });
  });
}
