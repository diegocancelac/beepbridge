import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/scanner_screen.dart';
import 'package:flutter_localizations/flutter_localizations.dart' show GlobalWidgetsLocalizations;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

PcRecord pc() => PcRecord(
      id: 'cd' * 16,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'CDCD CDCD CDCD CDCD',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
    );

Widget host(ScanBook book, {required bool online}) => MaterialApp(
      locale: const Locale('en'),
      supportedLocales: L.supportedLocales,
      localizationsDelegates: const [
        L.delegate,
        GlobalMaterialLocalizations.delegate,
        GlobalWidgetsLocalizations.delegate,
      ],
      home: Scaffold(body: ScanList(book: book, online: online)),
    );

void main() {
  sqfliteFfiInit();
  late Store store;
  late ScanBook book;

  setUp(() async {
    await TestWidgetsFlutterBinding.ensureInitialized().runAsync(() async {
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(pc());
      book = ScanBook(store, pc());
      // seq 1: sent, then the link dropped before any status.
      book.linkState('armed', null, 0, const []);
      book.linkReady((_, {release}) => true);
      await book.capture('SENT-1', 'qr');
      // seq 2: typed.
      final typed = await book.capture('TYPED-2', 'qr');
      await book.applyStatuses([(typed.seq, 'typed', null)]);
      book.linkLost();
      // seq 3: unsent (captured offline).
      await book.capture('UNSENT-3', 'qr');
    });
  });

  tearDown(() async {
    book.dispose();
    await store.close();
  });

  testWidgets('unsent and sent-unconfirmed look different, never by colour alone',
      (tester) async {
    await tester.pumpWidget(host(book, online: false));
    await tester.pumpAndSettle();

    final unsent = find.byKey(const ValueKey('scan-3'));
    final unconfirmed = find.byKey(const ValueKey('scan-1'));
    final typed = find.byKey(const ValueKey('scan-2'));
    expect(find.descendant(of: unsent, matching: find.textContaining('Not sent')), findsOneWidget);
    expect(find.descendant(of: unconfirmed, matching: find.textContaining('Sent, not confirmed')),
        findsOneWidget);
    expect(find.descendant(of: typed, matching: find.textContaining('Typed')), findsOneWidget);

    Icon iconOf(Finder row) =>
        tester.widget<Icon>(find.descendant(of: row, matching: find.byType(Icon)).first);
    final icons = {iconOf(unsent).icon, iconOf(unconfirmed).icon, iconOf(typed).icon};
    expect(icons.length, 3, reason: 'each state has its own icon');
  });

  testWidgets('only an unsent scan offers Discard', (tester) async {
    await tester.pumpWidget(host(book, online: false));
    await tester.pumpAndSettle();

    await tester.tap(find.text('SENT-1'));
    await tester.pumpAndSettle();
    expect(find.text('Discard'), findsNothing);
    expect(find.textContaining('cannot be discarded'), findsOneWidget);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    await tester.tap(find.text('UNSENT-3'));
    await tester.pumpAndSettle();
    expect(find.text('Discard'), findsOneWidget);
  });
}
