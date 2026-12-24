// Phone settings on a narrow screen with large text (SPEC §11.1.6).

import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app.dart' show appLocalizationsDelegates;
import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/settings_screen.dart';
import 'package:beepbridge/src/ui/theme.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

void main() {
  sqfliteFfiInit();

  for (final language in ['en', 'es']) {
    testWidgets('fits 320 px with text at 160 % ($language)', (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      late Store store;
      late AppState app;
      await tester.runAsync(() async {
        store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
        app = AppState(
          store,
          Settings(store),
          ffi.Identity(secret: Uint8List(32), publicKey: Uint8List(32), id: 'me'),
        );
        // The one setting that is only shown with this mode.
        await app.settings.set('duplicate_mode', DuplicateMode.cooldown);
      });
      await tester.pumpWidget(MaterialApp(
        theme: buildTheme(Brightness.light),
        locale: Locale(language),
        supportedLocales: L.supportedLocales,
        localizationsDelegates: appLocalizationsDelegates,
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(textScaler: const TextScaler.linear(1.6)),
          child: child!,
        ),
        home: SettingsScreen(app: app),
      ));
      await tester.pumpAndSettle();

      final titles = <String>{};
      for (var i = 0; i < 40; i++) {
        expect(tester.takeException(), isNull);
        for (final tile in tester.widgetList<ListTile>(find.byType(ListTile))) {
          if (tile.title case final Text title) {
            titles.add(title.data!);
            expect(tester.getSize(find.byWidget(title)).width, greaterThanOrEqualTo(200),
                reason: '"${title.data}" is squeezed');
          }
        }
        // Nothing is cut off, the choices of the lists included.
        for (final p in tester
            .renderObjectList<RenderParagraph>(find.byType(RichText, skipOffstage: false))) {
          expect(p.size.height + 0.5, greaterThanOrEqualTo(p.getMaxIntrinsicHeight(p.size.width)),
              reason: '"${p.text.toPlainText()}" is cut off');
        }
        await tester.drag(find.byType(ListView).first, const Offset(0, -200));
        await tester.pumpAndSettle();
      }
      expect(titles.length, greaterThanOrEqualTo(14), reason: 'the whole list was seen');

      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(() async {
        app.dispose();
        await store.close();
      });
    });
  }
}
