// The delegates the app registers (SPEC §13).

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app.dart';
// The class Material's text fields ask for lives in the package material_ui depends on.
// ignore: depend_on_referenced_packages
import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoLocalizations;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

void main() {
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
