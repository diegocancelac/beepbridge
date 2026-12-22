// The field sheets on the scanner screen (SPEC §11.1.4 and §11.1.5), without a camera.

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/connection.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/field_sheet.dart';
import 'package:beepbridge/src/ui/scanner_screen.dart';
import 'package:beepbridge/src/ui/theme.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

const lot = {'id': 'lot', 'label': 'Lot', 'type': 'text', 'mode': 'batch', 'required': true};
const qty = {'id': 'qty', 'label': 'Quantity', 'type': 'number', 'mode': 'each', 'required': true};
const size = {
  'id': 'size',
  'label': 'Size',
  'type': 'choice',
  'mode': 'each',
  'options': ['S', 'M'],
  'default': 'M',
};

String profiles(List<Map<String, Object?>> fields) => jsonEncode([
      {'id': 'inv', 'name': 'Inventory', 'fields': fields},
    ]);

class QuietConnection extends Connection {
  QuietConnection(ScanBook book, Store store)
      : super(
          book: book,
          store: store,
          secret: Uint8List(32),
          device: ffi.DeviceInfo(name: 'Test', platform: 'test', app: '0'),
        );

  @override
  void start() {}
}

void main() {
  sqfliteFfiInit();
  const pcId = 'efefefefefefefefefefefefefefefef';
  late Store store;
  late AppState app;

  /// The database works in real time, the widgets in fake time.
  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pumpAndSettle();
    // The second haptic pulse and the capture flash are timers, not frames.
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
  }

  Future<void> start(
    WidgetTester tester,
    List<Map<String, Object?>> fields, {
    Locale locale = const Locale('en'),
    Brightness brightness = Brightness.light,
  }) async {
    await tester.runAsync(() async {
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(PcRecord(
        id: pcId,
        name: 'Office-PC',
        publicKey: Uint8List(32),
        fingerprint: 'EFEF EFEF EFEF EFEF',
        addresses: ['192.168.1.20'],
        port: 47120,
        pairedAt: DateTime(2026),
        profilesJson: profiles(fields),
        activeProfile: 'inv',
      ));
      final settings = Settings(store);
      // No audio plugin under test.
      await settings.set('sound', false);
      app = AppState(
        store,
        settings,
        ffi.Identity(secret: Uint8List(32), publicKey: Uint8List(32), id: 'me'),
        connectionFactory: (book) => QuietConnection(book, store),
      );
      app.pcs = await store.pcs();
      await app.activate(pcId);
    });
    await tester.pumpWidget(MaterialApp(
      theme: buildTheme(brightness),
      locale: locale,
      supportedLocales: L.supportedLocales,
      localizationsDelegates: const [
        L.delegate,
        ...GlobalMaterialLocalizations.delegates,
      ],
      home: ScannerScreen(app: app, camera: false),
    ));
    await settle(tester);
  }

  tearDown(() async {
    app.dispose();
    await store.close();
  });

  Future<void> scan(WidgetTester tester, String code) async {
    final state = tester.state<ScannerScreenState>(find.byType(ScannerScreen));
    unawaited(state.onCode(code, 'qr'));
    await settle(tester);
  }

  Future<List<ScanRecord>> stored(WidgetTester tester) async =>
      (await tester.runAsync(() => store.recent(pcId)))!;

  Future<int> nextSeq(WidgetTester tester) async =>
      (await tester.runAsync(() => store.nextSeq(pcId)))!;

  Finder input(String id) =>
      find.descendant(of: find.byKey(ValueKey('field-$id')), matching: find.byType(TextField));

  Future<void> confirm(WidgetTester tester) async {
    await tester.tap(find.widgetWithText(FilledButton, 'Confirm'));
    await settle(tester);
  }

  testWidgets('a scan is queued only once its required fields are filled in', (tester) async {
    await start(tester, [qty, size]);
    await scan(tester, 'CODE-1');
    expect(find.byType(FieldSheet), findsOneWidget);
    expect(find.text('CODE-1'), findsOneWidget);
    expect(find.text('Size (optional)'), findsOneWidget);
    expect(tester.widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'M')).selected, isTrue);
    final number = tester.widget<TextField>(input('qty'));
    expect(number.keyboardType, const TextInputType.numberWithOptions(signed: true, decimal: true));
    expect(await stored(tester), isEmpty);

    // Another code while the sheet is open is not captured.
    await scan(tester, 'CODE-2');
    expect(find.byType(FieldSheet), findsOneWidget);
    expect(find.text('CODE-2'), findsNothing);

    await confirm(tester);
    expect(find.text('Required'), findsOneWidget);
    await tester.enterText(input('qty'), 'many');
    await confirm(tester);
    expect(find.text('Enter a number, such as 12 or 12.5'), findsOneWidget);
    expect(await nextSeq(tester), 1);

    await tester.enterText(input('qty'), ' 3 ');
    await tester.tap(find.widgetWithText(ChoiceChip, 'S'));
    await confirm(tester);
    expect(find.byType(FieldSheet), findsNothing);
    final s = (await stored(tester)).single;
    expect((s.code, s.seq, s.profile), ('CODE-1', 1, 'inv'));
    expect(s.fields, {'qty': '3', 'size': 'S'});
  });

  testWidgets('the default prefills and the last value is only suggested', (tester) async {
    await start(tester, [
      {...qty, 'default': '1'},
    ]);
    await scan(tester, 'A');
    expect(tester.widget<TextField>(input('qty')).controller!.text, '1');
    await tester.enterText(input('qty'), '12');
    await confirm(tester);

    await scan(tester, 'B');
    expect(tester.widget<TextField>(input('qty')).controller!.text, '1');
    await tester.tap(find.widgetWithText(ActionChip, 'Last: 12'));
    await confirm(tester);
    expect((await stored(tester)).map((s) => s.fields['qty']), ['12', '12']);
  });

  testWidgets('cancelling discards the scan and says so; a stray touch does not', (tester) async {
    await start(tester, [qty]);
    await scan(tester, 'CODE-1');
    // The barrier above the sheet and a downward drag do nothing.
    await tester.tapAt(const Offset(10, 10));
    await tester.drag(find.text('Fields for this scan'), const Offset(0, 500));
    await settle(tester);
    expect(find.byType(FieldSheet), findsOneWidget);

    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing);
    expect(find.text('Scan discarded, nothing was sent: CODE-1'), findsOneWidget);
    expect(await stored(tester), isEmpty);
    expect(await nextSeq(tester), 1);

    // The back gesture is a cancel too.
    await scan(tester, 'CODE-2');
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing);
    expect(await stored(tester), isEmpty);
  });

  testWidgets('batch fields are asked when the batch starts and edited from their chips',
      (tester) async {
    await start(tester, [lot]);
    expect(find.text('Batch 1 fields'), findsOneWidget);
    await tester.enterText(input('lot'), 'A7');
    await confirm(tester);
    expect(find.widgetWithText(ActionChip, 'Lot: A7'), findsOneWidget);

    // No `each` field: the scan goes straight in with the batch value.
    await scan(tester, 'ONE');
    expect(find.byType(FieldSheet), findsNothing);

    await tester.tap(find.byKey(const ValueKey('batch-lot')));
    await settle(tester);
    await tester.enterText(input('lot'), 'B9');
    await confirm(tester);
    await scan(tester, 'TWO');
    final scans = await stored(tester);
    expect([for (final s in scans) (s.code, s.fields['lot'])], [('TWO', 'B9'), ('ONE', 'A7')]);

    // A new batch asks again, offering the last value.
    await tester.tap(find.byType(PopupMenuButton<String>));
    await tester.pumpAndSettle();
    await tester.tap(find.text('New batch'));
    await settle(tester);
    expect(find.text('Batch 2 fields'), findsOneWidget);
    expect(tester.widget<TextField>(input('lot')).controller!.text, isEmpty);
    expect(find.widgetWithText(ActionChip, 'Last: B9'), findsOneWidget);
  });

  testWidgets('with the batch fields unanswered, a scan asks them first', (tester) async {
    await start(tester, [lot, qty]);
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing, reason: 'dismissed: it does not come back');
    expect(find.widgetWithText(ActionChip, 'Lot: not set'), findsOneWidget);

    await scan(tester, 'A');
    expect(find.text('Batch 1 fields'), findsOneWidget);
    await tester.enterText(input('lot'), 'A7');
    await confirm(tester);
    expect(find.text('Fields for this scan'), findsOneWidget);
    await tester.enterText(input('qty'), '2');
    await confirm(tester);
    expect((await stored(tester)).single.fields, {'lot': 'A7', 'qty': '2'});
  });

  testWidgets('cancelling the batch sheet of a scan discards the scan', (tester) async {
    await start(tester, [lot, qty]);
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await settle(tester);
    await scan(tester, 'A');
    await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing);
    expect(find.text('Scan discarded, nothing was sent: A'), findsOneWidget);
    expect(await stored(tester), isEmpty);
  });

  testWidgets('a change of the fields on the PC closes the sheet and discards the scan',
      (tester) async {
    await start(tester, [qty]);
    await scan(tester, 'A');
    await tester.enterText(input('qty'), '2');
    await tester.runAsync(() async {
      app.book!.pc.profilesJson = profiles([qty, size]);
      await app.book!.profilesUpdated();
    });
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing);
    expect(find.textContaining('The profile changed on the PC'), findsOneWidget);
    expect(await stored(tester), isEmpty);

    await tester.tap(find.widgetWithText(FilledButton, 'OK'));
    await settle(tester);
    await scan(tester, 'A');
    expect(find.text('Size (optional)'), findsOneWidget, reason: 'the new definition');
  });

  testWidgets('a deleted profile closes the sheet and discards the scan', (tester) async {
    await start(tester, [qty]);
    await scan(tester, 'A');
    await tester.runAsync(() async {
      app.book!.pc.profilesJson = jsonEncode([
        {'id': 'default', 'name': 'Default', 'fields': <Object>[]},
      ]);
      await app.book!.profilesUpdated();
    });
    await settle(tester);
    expect(find.byType(FieldSheet), findsNothing);
    expect(find.textContaining('The profile changed on the PC'), findsOneWidget);
    expect(await stored(tester), isEmpty);
  });

  for (final (brightness, language) in [(Brightness.light, 'en'), (Brightness.dark, 'es')]) {
    testWidgets('the sheet is accessible: ${brightness.name}, $language', (tester) async {
      final semantics = tester.ensureSemantics();
      await start(tester, [qty, size], locale: Locale(language), brightness: brightness);
      await scan(tester, 'CODE-1');
      expect(find.text(language == 'es' ? 'Campos de este escaneo' : 'Fields for this scan'),
          findsOneWidget);
      await tester.tap(find.byType(FilledButton));
      await settle(tester);
      expect(find.text(language == 'es' ? 'Obligatorio' : 'Required'), findsOneWidget);
      await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      await expectLater(tester, meetsGuideline(textContrastGuideline));
      semantics.dispose();
    });
  }
}
