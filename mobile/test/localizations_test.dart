// The delegates the app registers (SPEC §13).

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/ui/texts.dart';
// The class Material's text fields ask for lives in the package material_ui depends on.
// ignore: depend_on_referenced_packages
import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoLocalizations;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  test('a scan typed in part names both things that can cut one off', () {
    ScanRecord scan(ScanState state) => ScanRecord(
          pcId: 'pc',
          seq: 1,
          code: '1',
          format: 'qr',
          capturedAt: DateTime(2026),
          state: state,
          reason: 'focus_changed',
        );
    for (final (language, window, lock) in [
      ('en', 'window', 'screen locked'),
      ('es', 'ventana', 'bloqueó la pantalla'),
    ]) {
      final l = lookupL(Locale(language));
      final cut = scanReasonText(l, scan(ScanState.uncertain));
      expect(cut, allOf(contains(window), contains(lock)));
      expect(l.partlyTypedNotice, allOf(contains(window), contains(lock)));
      // Handed back untyped, it was the window: a lock then says `screen_locked`.
      expect(scanReasonText(l, scan(ScanState.unsent)), isNot(contains(lock)));
    }
  });

  testWidgets('Cupertino texts are translated too', (tester) async {
    late BuildContext context;
    await tester.pumpWidget(MaterialApp(
      locale: const Locale('es'),
      supportedLocales: L.supportedLocales,
      localizationsDelegates: appLocalizationsDelegates,
      home: Builder(builder: (c) {
        context = c;
        return const SizedBox();
      }),
    ));
    await tester.pumpAndSettle();
    expect(CupertinoLocalizations.of(context).pasteButtonLabel, 'Pegar');
  });
}
