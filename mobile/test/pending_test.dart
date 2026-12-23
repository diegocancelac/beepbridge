import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/banner.dart';
import 'package:beepbridge/src/ui/pending_screen.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

PcRecord pc() => PcRecord(
      id: 'ef' * 16,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'EFEF EFEF EFEF EFEF',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
    );

Widget host(Widget body, {Locale locale = const Locale('en')}) => MaterialApp(
      locale: locale,
      supportedLocales: L.supportedLocales,
      localizationsDelegates: const [
        L.delegate,
        ...GlobalMaterialLocalizations.delegates,
      ],
      home: body,
    );

void main() {
  sqfliteFfiInit();
  late Store store;
  late ScanBook book;
  final written = <(int, String?)>[];
  final cancelled = <String>[];

  setUp(() async {
    written.clear();
    cancelled.clear();
    await TestWidgetsFlutterBinding.ensureInitialized().runAsync(() async {
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(pc());
      book = ScanBook(store, pc(), graceWindow: () => Duration.zero, releaseId: () => 'rel-1');
      await book.load();
      // Two held scans, one sent and unconfirmed, one uncertain.
      await book.capture('HELD-1', 'qr');
      await book.capture('HELD-2', 'qr');
      book.linkState('armed', null, 0, const []);
      book.linkReady((s, {release}) {
        written.add((s.seq, release));
        return true;
      }, canceller: (id) {
        cancelled.add(id);
        return true;
      });
      final lost = await store.capture(pc().id, 'LOST-3', 'qr', DateTime.now());
      lost.state = ScanState.uncertain;
      lost.reason = 'crashed';
      await store.updateScan(lost);
      await book.load();
    });
  });

  tearDown(() async {
    book.dispose();
    await store.close();
  });

  Future<void> pump(WidgetTester tester) async {
    await tester.pumpWidget(host(PendingScreen(book: book)));
    await tester.pump();
  }

  testWidgets('lists what the phone holds and what the PC could not vouch for', (tester) async {
    await pump(tester);
    expect(find.text('Held by this phone (2)'), findsOneWidget);
    expect(find.text('HELD-1'), findsOneWidget);
    expect(find.text('LOST-3'), findsOneWidget);
    expect(find.text('May or may not be typed (1)'), findsOneWidget);
    expect(find.text('Resend'), findsOneWidget);
    expect(find.text('Mark as typed'), findsOneWidget);
    expect(find.text('Send all'), findsOneWidget);
    expect(find.text('Discard unsent'), findsOneWidget);
  });

  testWidgets('Send all releases the backlog in order and shows it as waiting for the PC',
      (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send all'));
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pump();
    expect(written, [(1, 'rel-1'), (2, 'rel-1')]);
    expect(find.text('Waiting for the PC (2)'), findsOneWidget);
    expect(find.textContaining('cannot be discarded'), findsOneWidget);
    expect(find.text('Send all'), findsNothing, reason: 'no backlog left to send');
  });

  testWidgets('Send selected sends only the ticked scan', (tester) async {
    await pump(tester);
    await tester.tap(find.byKey(const ValueKey('pending-2')));
    await tester.pump();
    expect(find.text('Send 1 selected'), findsOneWidget);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send 1 selected'));
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pump();
    expect(written, [(2, 'rel-1')]);
    expect(find.text('HELD-1'), findsOneWidget, reason: 'the other one is still backlog');
  });

  testWidgets('Send explains itself when the PC is not ready', (tester) async {
    await pump(tester);
    book.linkState('paused', 'paused', 0, const []);
    await tester.pump();
    await tester.tap(find.text('Send all'));
    await tester.pump();
    expect(find.textContaining('Cannot send now'), findsOneWidget);
    expect(written, isEmpty);
  });

  testWidgets('Resend creates a new scan and sends it with a countdown; the old one goes away',
      (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Resend'));
      await Future<void>.delayed(const Duration(milliseconds: 300));
    });
    await tester.pump();
    expect(written, [(4, 'rel-1')]);
    expect(find.text('May or may not be typed (1)'), findsNothing);
  });

  testWidgets('Mark as typed removes the uncertain scan and sends nothing', (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Mark as typed'));
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    await tester.pump();
    expect(find.text('LOST-3'), findsNothing);
    expect(written, isEmpty);
  });

  testWidgets('Discard unsent asks first and only touches the backlog', (tester) async {
    await pump(tester);
    await tester.tap(find.text('Discard unsent'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Discard 2 unsent scans?'), findsOneWidget);
    await tester.tap(find.text('Discard'));
    // One scan after another, each with a turn of the fake clock and one of SQLite.
    for (var i = 0; i < 10; i++) {
      await tester.pump();
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    }
    await tester.pumpAndSettle();
    expect(find.text('HELD-1'), findsNothing);
    expect(find.text('HELD-2'), findsNothing);
    expect(find.text('LOST-3'), findsOneWidget);
  });

  testWidgets('the countdown banner shows the target and cancels the release', (tester) async {
    await pump(tester);
    await tester.runAsync(() async {
      await tester.tap(find.text('Send all'));
      await Future<void>.delayed(const Duration(milliseconds: 200));
    });
    book.countdown('rel-1', 5, 'Notepad');
    await tester.pump();
    expect(find.byType(CountdownBanners), findsOneWidget);
    expect(find.textContaining('Typing 2 scans in 5 s into: Notepad'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pump();
    expect(cancelled, ['rel-1']);

    // The window changed: the banner follows.
    book.countdown('rel-1', 4, 'Browser');
    await tester.pump();
    expect(find.textContaining('into: Browser'), findsOneWidget);
    book.countdown('rel-1', 4, null);
    await tester.pump();
    expect(find.textContaining('into the window in focus'), findsOneWidget);
    // Let the periodic ticker go away with the widget.
    await tester.pumpWidget(const SizedBox());
  });

  for (final (language, state, warning) in [
    ('en', 'Typed only in part', 'Delete what was written before pressing Resend'),
    ('es', 'Tecleado solo en parte', 'Borra lo que quedó escrito antes de pulsar Reenviar'),
  ]) {
    testWidgets('a scan typed only in part says so and what to do before Resend ($language)',
        (tester) async {
      await tester.runAsync(() async {
        final s = (await store.scan(pc().id, 3))!..reason = 'focus_changed';
        await store.updateScan(s);
        await book.load();
      });
      await tester.pumpWidget(host(PendingScreen(book: book), locale: Locale(language)));
      await tester.pump();
      expect(find.textContaining('$state. $warning'), findsOneWidget);
    });
  }

  testWidgets('it reads in Spanish too', (tester) async {
    await tester.pumpWidget(host(PendingScreen(book: book), locale: const Locale('es')));
    await tester.pump();
    expect(find.text('Escaneos pendientes'), findsOneWidget);
    expect(find.text('Retenidos en este móvil (2)'), findsOneWidget);
    expect(find.text('Enviar todo'), findsOneWidget);
    expect(find.text('Reenviar'), findsOneWidget);
  });
}
