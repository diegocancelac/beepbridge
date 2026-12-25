import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/connection.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/scanner_screen.dart';
import 'package:flutter_localizations/flutter_localizations.dart' show GlobalWidgetsLocalizations;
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

  group('aim window', () {
    // A 1000×500 camera image shown with BoxFit.cover in a 400×200 preview: scale 0.4, no crop.
    const image = Size(1000, 500);
    const preview = Size(400, 200);
    final aim = Rect.fromCenter(center: const Offset(200, 100), width: 240, height: 140);

    List<Offset> box(double cx, double cy, {double half = 20}) => [
          Offset(cx - half, cy - half),
          Offset(cx + half, cy - half),
          Offset(cx + half, cy + half),
          Offset(cx - half, cy + half),
        ];

    test('the centre of the image is the centre of the preview', () {
      final c = centreOnPreview(box(500, 250), image, preview)!;
      expect(c.dx, closeTo(200, 1e-9));
      expect(c.dy, closeTo(100, 1e-9));
    });

    test('a code at the edge of the preview is outside the aim window', () {
      expect(aimAccepts(box(500, 250), image, preview, aim), isTrue);
      expect(aimAccepts(box(40, 250), image, preview, aim), isFalse, reason: 'far left');
      expect(aimAccepts(box(500, 20), image, preview, aim), isFalse, reason: 'top edge');
    });

    test('BoxFit.cover crops the sides of a wider image', () {
      // Image 2000×500 in a 400×200 preview: scale 0.4 (height), 800 px wide, 200 px cut each side.
      const wide = Size(2000, 500);
      final c = centreOnPreview(box(1000, 250), wide, preview)!;
      expect(c.dx, closeTo(200, 1e-9));
      // A code at x=100 would be at 40-200 = -160: outside the preview, so outside the aim.
      expect(aimAccepts(box(100, 250), wide, preview, aim), isFalse);
      // x=700 → 280-200 = 80 → inside the preview, left edge of the aim window (80..320).
      expect(centreOnPreview(box(700, 250), wide, preview)!.dx, closeTo(80, 1e-9));
    });

    test('the centre is that of the bounding box, whatever the corner order', () {
      final c = centreOnPreview([
        const Offset(480, 230),
        const Offset(560, 240),
        const Offset(540, 300),
        const Offset(470, 290),
      ], image, preview)!;
      expect(c.dx, closeTo((470 + 560) / 2 * 0.4, 1e-9));
      expect(c.dy, closeTo((230 + 300) / 2 * 0.4, 1e-9));
    });

    test('turning the image by quarter turns moves the corners the same way', () {
      // Portrait preview 200×400 showing a landscape 1000×500 image turned a quarter clockwise.
      const portrait = Size(200, 400);
      // The image's top-left corner (0,0) goes to the top-right of the turned image.
      final topLeft = centreOnPreview([Offset.zero], image, portrait, quarterTurns: 1)!;
      expect(topLeft.dx, closeTo(200, 1e-9));
      expect(topLeft.dy, closeTo(0, 1e-9));
      // Its centre stays the centre.
      final mid = centreOnPreview(box(500, 250), image, portrait, quarterTurns: 1)!;
      expect(mid.dx, closeTo(100, 1e-9));
      expect(mid.dy, closeTo(200, 1e-9));
      // Half a turn mirrors both axes; three quarters is the opposite of one.
      final half = centreOnPreview([const Offset(0, 0)], image, preview, quarterTurns: 2)!;
      expect(half.dx, closeTo(400, 1e-9));
      expect(half.dy, closeTo(200, 1e-9));
      final three = centreOnPreview([Offset.zero], image, portrait, quarterTurns: 3)!;
      expect(three.dx, closeTo(0, 1e-9));
      expect(three.dy, closeTo(400, 1e-9));
    });

    test('a platform that gives no corners cannot be judged, so the code is accepted', () {
      expect(aimAccepts(const [], image, preview, aim), isTrue);
      expect(centreOnPreview(const [], image, preview), isNull);
    });

    test('of several codes the one closest to the centre wins', () {
      final centres = <Offset?>[
        const Offset(120, 100),
        const Offset(210, 95),
        const Offset(300, 100),
      ];
      expect(closestToAim(centres, aim), 1);
      expect(closestToAim(const [], aim), -1);
      // A code without corners ranks after any that has them.
      expect(closestToAim([null, const Offset(300, 100)], aim), 1);
      expect(closestToAim([null, null], aim), 0);
    });
  });

  group('duplicate guard', () {
    final t0 = DateTime(2026, 1, 1, 12);
    DateTime at(int ms) => t0.add(Duration(milliseconds: ms));

    test('after-leaving-frame: a label held in view is scanned once', () {
      final g = DuplicateGuard();
      expect(g.allow('A', at(0)), isTrue);
      // The camera keeps seeing it, frame after frame, for five seconds.
      for (var ms = 100; ms <= 5000; ms += 100) {
        expect(g.allow('A', at(ms)), isFalse, reason: 'at $ms ms');
      }
    });

    test('after-leaving-frame: it counts again once it was out of frame for a second', () {
      final g = DuplicateGuard();
      expect(g.allow('A', at(0)), isTrue);
      expect(g.allow('A', at(500)), isFalse);
      // Last seen at 500 ms; back at 1400 ms is only 0.9 s later.
      expect(g.allow('A', at(1400)), isFalse);
      // Last seen at 1400 ms; back after 1 s of absence.
      expect(g.allow('A', at(2400)), isTrue);
    });

    test('after-leaving-frame: another code is not affected', () {
      final g = DuplicateGuard();
      expect(g.allow('A', at(0)), isTrue);
      expect(g.allow('B', at(50)), isTrue);
      expect(g.allow('A', at(100)), isFalse);
    });

    test('never-in-batch: a code is accepted once until the batch changes', () {
      final g = DuplicateGuard(mode: DuplicateMode.neverInBatch);
      expect(g.allow('A', at(0)), isTrue);
      expect(g.allow('A', at(60000)), isFalse, reason: 'a minute later is still the same batch');
      g.newBatch();
      expect(g.allow('A', at(61000)), isTrue);
    });

    test('never-in-batch: what the batch already holds counts after a restart', () {
      final g = DuplicateGuard(mode: DuplicateMode.neverInBatch)..primeBatch(['A', 'B']);
      expect(g.allow('A', at(0)), isFalse);
      expect(g.allow('C', at(0)), isTrue);
    });

    test('cooldown: the same code is accepted again after N seconds, counted from the scan', () {
      final g = DuplicateGuard(mode: DuplicateMode.cooldown, cooldown: const Duration(seconds: 5));
      expect(g.allow('A', at(0)), isTrue);
      // Seen all the time: the cooldown runs from the accepted scan, not from the last sighting.
      for (var s = 1; s < 5; s++) {
        expect(g.allow('A', at(s * 1000)), isFalse, reason: 'at $s s');
      }
      expect(g.allow('A', at(5000)), isTrue);
      expect(g.allow('A', at(5100)), isFalse);
    });

    test('only the modes where a refusal is not just the label staying in view explain themselves', () {
      expect(DuplicateGuard().explainsRefusals, isFalse);
      expect(DuplicateGuard(mode: DuplicateMode.neverInBatch).explainsRefusals, isTrue);
      expect(DuplicateGuard(mode: DuplicateMode.cooldown).explainsRefusals, isTrue);
    });

    test('mode ids round trip and unknown ones fall back to the default', () {
      for (final m in DuplicateMode.values) {
        expect(DuplicateMode.parse(m.id), m);
      }
      expect(DuplicateMode.parse(null), DuplicateMode.afterLeavingFrame);
      expect(DuplicateMode.parse('whatever'), DuplicateMode.afterLeavingFrame);
    });
  });

  group('formats setting', () {
    test('nothing stored gives the defaults of the spec', () {
      expect(parseFormats(null), defaultFormats);
      expect(parseFormats(''), defaultFormats);
      expect(defaultFormats, hasLength(9));
    });

    test('unknown names are dropped and the order is the list order', () {
      expect(parseFormats('ean13,nope,qr'), ['qr', 'ean13']);
    });

    test('a list with nothing usable gives the defaults rather than a scanner that reads nothing', () {
      expect(parseFormats('nope'), defaultFormats);
    });

    test('every format has a scanner format', () {
      for (final f in allFormats) {
        expect(scanFormatByName.containsKey(f), isTrue, reason: f);
      }
    });
  });

  group('batch and schema v3', () {
    late Store store;

    setUp(() async {
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(pc());
    });

    tearDown(() => store.close());

    test('a new batch starts at 1 and survives a restart of the book', () async {
      final book = ScanBook(store, pc());
      await book.load();
      expect(book.batch, 1);
      await book.newBatch();
      await book.newBatch();
      expect(book.batch, 3);
      book.dispose();
      final again = ScanBook(store, pc());
      await again.load();
      expect(again.batch, 3);
      again.dispose();
    });

    test('scans carry their batch and the batch knows its codes, not the discarded ones', () async {
      final book = ScanBook(store, pc());
      await book.load();
      final a = await book.capture('A', 'qr');
      await book.capture('B', 'qr');
      await book.newBatch();
      await book.capture('C', 'qr');
      expect(a.batch, 1);
      expect(await book.batchCodes(), {'C'});
      expect(await store.codesInBatch(pc().id, 1), {'A', 'B'});
      await book.discard(a.seq);
      expect(await store.codesInBatch(pc().id, 1), {'B'}, reason: 'discarded was never typed');
      book.dispose();
    });

    test('forgetting the PC forgets its batch', () async {
      final book = ScanBook(store, pc());
      await book.load();
      await book.newBatch();
      book.dispose();
      await store.forgetPc(pc().id);
      expect((await store.readSettings()).containsKey(Store.batchKey(pc().id)), isFalse);
    });

    test('upgrading from version 2 keeps the scans and adds the batch column', () async {
      final dir = await Directory.systemTemp.createTemp('bb-mig3');
      addTearDown(() => dir.delete(recursive: true));
      final path = '${dir.path}/beepbridge.db';
      final old = await databaseFactoryFfi.openDatabase(
        path,
        options: OpenDatabaseOptions(
          version: 2,
          onCreate: (db, _) async {
            await db.execute('CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)');
            await db.execute('''
              CREATE TABLE pcs (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, local_name TEXT, public_key BLOB NOT NULL,
                fingerprint TEXT NOT NULL, addresses TEXT NOT NULL, port INTEGER NOT NULL,
                last_address TEXT, paired_at INTEGER NOT NULL, next_seq INTEGER NOT NULL,
                profiles_rev INTEGER NOT NULL, profiles_json TEXT,
                active_profile TEXT NOT NULL DEFAULT 'default'
              )''');
            await db.execute('''
              CREATE TABLE scans (
                pc_id TEXT NOT NULL, seq INTEGER NOT NULL, code TEXT NOT NULL, format TEXT NOT NULL,
                captured_at INTEGER NOT NULL, state TEXT NOT NULL, reason TEXT,
                updated_at INTEGER NOT NULL, profile TEXT NOT NULL DEFAULT 'default',
                PRIMARY KEY (pc_id, seq)
              )''');
            await db.execute('CREATE INDEX scans_state ON scans (pc_id, state)');
          },
        ),
      );
      await old.insert('scans', {
        'pc_id': 'ef' * 16,
        'seq': 4,
        'code': 'OLD',
        'format': 'qr',
        'captured_at': 1,
        'state': 'typed',
        'updated_at': 1,
        'profile': 'inv',
      });
      await old.close();

      final upgraded = await Store.open(factory: databaseFactoryFfi, path: path);
      final s = await upgraded.scan('ef' * 16, 4);
      expect(s!.code, 'OLD');
      expect(s.profile, 'inv');
      expect(s.batch, 0, reason: 'scans from before batches belong to none');
      expect(s.resentOf, isNull);
      await upgraded.close();
    });
  });

  test('in a burst offline, each scan gives its own pending event with the running count', () async {
    final store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(pc());
    final book = ScanBook(store, pc());
    await book.load();
    final counts = <int>[];
    final sub = book.feedback.listen((e) {
      if (e.outcome == Outcome.pending) counts.add(e.pendingCount);
    });
    for (final c in ['A', 'B', 'C', 'D', 'E']) {
      await book.capture(c, 'qr');
    }
    await Future<void>.delayed(Duration.zero);
    await sub.cancel();
    // The scanner screen shows one notice and replaces it ("5 pending"); every scan still
    // plays its sound because every scan has its own event.
    expect(counts, [1, 2, 3, 4, 5]);
    book.dispose();
    await store.close();
  });

  group('scanner screen', () {
    late Store store;
    late AppState app;

    Future<void> start(WidgetTester tester, {String mode = 'single'}) async {
      await tester.runAsync(() async {
        store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
        await store.savePc(pc());
        final settings = Settings(store);
        await settings.set('scan_mode', mode);
        // No audio plugin under test.
        await settings.set('sound', false);
        app = AppState(
          store,
          settings,
          ffi.Identity(secret: Uint8List(32), publicKey: Uint8List(32), id: 'me'),
          connectionFactory: (book) => QuietConnection(book, store),
        );
        app.pcs = await store.pcs();
        await app.activate(pc().id);
      });
      await tester.pumpWidget(MaterialApp(
        locale: const Locale('en'),
        supportedLocales: L.supportedLocales,
        localizationsDelegates: const [
          L.delegate,
          GlobalMaterialLocalizations.delegate,
          GlobalWidgetsLocalizations.delegate,
        ],
        home: ScannerScreen(app: app, camera: false),
      ));
      await tester.pump();
    }

    tearDown(() async {
      app.dispose();
      await store.close();
    });

    testWidgets('the mode toggle switches between single and burst, and says which one is on',
        (tester) async {
      await start(tester);
      expect(find.byTooltip('Switch to burst mode (keeps scanning)'), findsOneWidget);
      expect(find.byIcon(Icons.looks_one), findsOneWidget);

      await tester.tap(find.byTooltip('Switch to burst mode (keeps scanning)'));
      await tester.pump();
      expect(find.byTooltip('Switch to single mode (one scan, then pause)'), findsOneWidget);
      expect(find.byIcon(Icons.burst_mode), findsOneWidget);
      expect(find.byIcon(Icons.looks_one), findsNothing, reason: 'the icon changes, not only a colour');
    });

    testWidgets('the scanner opens in the mode chosen in the settings', (tester) async {
      await start(tester, mode: 'burst');
      expect(find.byTooltip('Switch to single mode (one scan, then pause)'), findsOneWidget);
    });

    testWidgets('a scan sent while its sheet was open says it cannot be discarded',
        (tester) async {
      await start(tester);
      await tester.runAsync(() => app.book!.capture('HELD', 'qr'));
      await tester.pump();
      await tester.tap(find.text('HELD').last);
      await tester.pumpAndSettle();
      expect(find.text('Discard'), findsOneWidget);

      // The connection comes back and sends it while the sheet is open.
      await tester.runAsync(() async {
        app.book!
          ..linkState('armed', null, 0, const [])
          ..linkReady((s, {release}) => true);
        await Future<void>.delayed(const Duration(milliseconds: 200));
      });
      await tester.pump();
      await tester.runAsync(() async {
        await tester.tap(find.text('Discard'));
        await Future<void>.delayed(const Duration(milliseconds: 200));
      });
      await tester.pumpAndSettle();

      expect(find.textContaining('It cannot be discarded'), findsOneWidget);
      expect(find.text('Discard'), findsNothing);
      expect(app.book!.recent.single.state, ScanState.sent);
      // The suspect-link timer of the scan.
      app.book!.linkLost();
    });

    testWidgets('a new batch is announced and the book moves on', (tester) async {
      await start(tester);
      await tester.tap(find.byType(PopupMenuButton<String>));
      await tester.pumpAndSettle();
      await tester.tap(find.text('New batch'));
      // The batch number is written to SQLite, which needs real time.
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 200)));
      await tester.pumpAndSettle();
      expect(find.text('Batch 2 started'), findsOneWidget);
      expect(app.book!.batch, 2);
    });
  });
}
