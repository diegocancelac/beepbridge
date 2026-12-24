// Scan history (SPEC §9.4, §10.2, §11.1.7): what may be deleted, retention, export and the
// history screen.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/l10n/app_localizations.dart';
import 'package:beepbridge/src/app.dart' show appLocalizationsDelegates;
import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/connection.dart';
import 'package:beepbridge/src/export.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/history_screen.dart';
import 'package:beepbridge/src/ui/scanner_screen.dart';
import 'package:beepbridge/src/ui/settings_screen.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

final pcId = 'ab' * 16;
final otherId = 'cd' * 16;

const inventory = '[{"id":"inv","name":"Inventory","fields":['
    '{"id":"lot","label":"Lot","type":"text","mode":"batch"},'
    '{"id":"qty","label":"Quantity","type":"number","mode":"each"}]}]';

PcRecord pc({String? id, String name = 'Office-PC', String? profiles}) => PcRecord(
      id: id ?? pcId,
      name: name,
      publicKey: Uint8List(32),
      fingerprint: 'ABAB ABAB ABAB ABAB',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
      profilesJson: profiles,
      activeProfile: profiles == null ? defaultProfileId : 'inv',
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
  late Store store;
  late Directory cache;
  late AppState app;
  final shared = <(String, List<int>)>[];
  var dismiss = false;
  var now = DateTime(2026, 12, 22, 12);

  Future<void> open() async {
    cache = await Directory.systemTemp.createTemp('bb-cache');
    store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(pc(profiles: inventory));
    shared.clear();
    dismiss = false;
    now = DateTime(2026, 12, 22, 12);
    app = AppState(
      store,
      Settings(store),
      ffi.Identity(secret: Uint8List(32), publicKey: Uint8List(32), id: 'me'),
      connectionFactory: (book) => QuietConnection(book, store),
      exporter: Exporter(
        cacheDirectory: () async => cache,
        share: (path, _) async {
          shared.add((path, await File(path).readAsBytes()));
          return dismiss;
        },
      ),
      clock: () => now,
    );
    app.pcs = await store.pcs();
    await app.activate(pcId);
  }

  Future<void> close() async {
    app.dispose();
    await store.close();
    await cache.delete(recursive: true);
  }

  /// A stored scan in [state], taken [daysAgo].
  Future<ScanRecord> scan(
    String code, {
    ScanState state = ScanState.typed,
    int batch = 1,
    int daysAgo = 0,
    int? resentOf,
    String? on,
  }) async {
    final s = await store.capture(
      on ?? pcId,
      code,
      'qr',
      now.subtract(Duration(days: daysAgo)),
      batch: batch,
      resentOf: resentOf,
    );
    s.state = state;
    await store.updateScan(s);
    return s;
  }

  Future<List<String>> codes() async =>
      [for (final s in await store.history()) s.code]..sort();

  Future<List<String>> openUncertain() async =>
      [for (final s in await store.openUncertain(pcId)) s.code];

  group('deleting', () {
    setUp(open);
    tearDown(close);

    test('pending, unconfirmed and unresolved uncertain scans are never deleted', () async {
      for (final state in ScanState.values) {
        await scan(state.name, state: state);
      }
      final done = await app.deleteHistory();
      expect(await codes(), ['queued', 'sent', 'uncertain', 'unsent']);
      expect((done.deleted, done.kept), (4, 4));
      expect(await store.nextSeq(pcId), 9, reason: 'seq is never used again');
      expect((await store.openScans(pcId)).length, 3);
      expect(await openUncertain(), ['uncertain']);
    });

    test('a chain of resends goes whole', () async {
      final a = await scan('A', state: ScanState.uncertain);
      final b = await scan('B', state: ScanState.uncertain, resentOf: a.seq);
      await scan('C', resentOf: b.seq);
      final done = await app.deleteHistory();
      expect((done.deleted, done.kept), (3, 0));
    });

    // Deleting the resend alone would put the original back in "Pending", and resending it
    // from there would type the code twice.
    test('a chain with something open stays whole', () async {
      final a = await scan('A', state: ScanState.uncertain);
      await scan('A again', state: ScanState.unsent, resentOf: a.seq);
      final c = await scan('C', state: ScanState.uncertain);
      await scan('C again', state: ScanState.uncertain, resentOf: c.seq);
      final done = await app.deleteHistory();
      expect((done.deleted, done.kept), (0, 4));
      expect(await openUncertain(), ['C again']);
    });

    test('a batch that holds only the resend keeps it with its original', () async {
      final a = await scan('A', state: ScanState.uncertain, batch: 1);
      await scan('A again', batch: 2, resentOf: a.seq);
      final done = await app.deleteHistory(pcId: pcId, batch: 2);
      expect(await openUncertain(), isEmpty, reason: 'it must not come back to Pending');
      expect((done.deleted, done.kept), (0, 1));
      expect(await codes(), ['A', 'A again']);
      expect((await app.deleteHistory(pcId: pcId, batch: 1)).kept, 1);
      expect((await app.deleteHistory()).deleted, 2, reason: 'all of it covers both');
    });

    test('a batch of one PC leaves the others', () async {
      await store.savePc(pc(id: otherId, name: 'Other'));
      app.pcs = await store.pcs();
      await scan('mine', batch: 1);
      await scan('later', batch: 2);
      await scan('theirs', batch: 1, on: otherId);
      await app.deleteHistory(pcId: pcId, batch: 1);
      expect(await codes(), ['later', 'theirs']);
    });

    test('clearing forgets the suggested values, not those of the current batch', () async {
      await store.savePc(pc(id: otherId, name: 'Other'));
      app.pcs = await store.pcs();
      await store.writeSetting(Store.lastValuesKey(otherId), '{"inv":{"lot":"Z"}}');
      final book = app.book!;
      await book.setBatchValues(book.profile, {'lot': 'A7'});
      expect(book.lastValue('inv', 'lot'), 'A7');

      var deletions = 0;
      final sub = book.historyDeleted.listen((_) => deletions++);
      await app.deleteHistory();
      await Future<void>.delayed(Duration.zero);
      await sub.cancel();

      expect(book.lastValue('inv', 'lot'), isNull);
      final keys = (await store.readSettings()).keys;
      expect(keys.where((k) => k.startsWith('last_values:')), isEmpty);
      expect(book.batchValues(), {'lot': 'A7'});
      expect(deletions, 1);
      // A later answer does not bring the old ones back.
      await book.setBatchValues(book.profile, {'lot': 'B'});
      final stored = (await store.readSettings())[Store.lastValuesKey(pcId)]!;
      expect(jsonDecode(stored), {'inv': {'lot': 'B'}});
    });
  });

  group('retention', () {
    setUp(open);
    tearDown(close);

    test('is off unless chosen, and an unreadable value keeps everything', () async {
      await store.writeSetting('retention_days', '1');
      final settings = Settings(store);
      await settings.load();
      expect(settings.retentionDays, 0);
      await scan('old', daysAgo: 1000, batch: 0);
      await app.applyRetention();
      expect(await codes(), ['old']);
    });

    test('removes settled scans older than the limit, outside the current batch', () async {
      for (final state in ScanState.values) {
        await scan('${state.name} old', state: state, daysAgo: 31);
        await scan('${state.name} new', state: state, daysAgo: 29);
      }
      await app.book!.newBatch();
      await scan('current old', batch: 2, daysAgo: 400);
      await app.settings.set('retention_days', 30);
      await app.applyRetention();
      expect((await codes()).where((c) => c.endsWith(' old')), [
        'current old',
        'queued old',
        'sent old',
        'uncertain old',
        'unsent old',
      ]);
      expect((await codes()).where((c) => c.endsWith(' new')).length, ScanState.values.length);
      expect(await store.nextSeq(pcId), 18);
    });

    test('keeps a chain while any of it is recent', () async {
      final a = await scan('A', state: ScanState.uncertain, daysAgo: 100, batch: 0);
      await scan('A again', daysAgo: 1, resentOf: a.seq, batch: 0);
      await app.settings.set('retention_days', 90);
      await app.applyRetention();
      expect(await codes(), ['A', 'A again']);
      expect(await openUncertain(), isEmpty);

      now = now.add(const Duration(days: 90));
      await app.applyRetention();
      expect(await codes(), isEmpty);
    });

    test('a new batch lets the one that ended go, and keeps the suggestions', () async {
      final book = app.book!;
      await book.setBatchValues(book.profile, {'lot': 'A7'});
      await scan('old', daysAgo: 40);
      await app.settings.set('retention_days', 30);
      await app.applyRetention();
      expect(await codes(), ['old'], reason: 'the current batch is not touched');
      await book.newBatch();
      expect(await codes(), isEmpty);
      expect(book.recent, isEmpty);
      expect(book.lastValue('inv', 'lot'), 'A7');
    });
  });

  group('export', () {
    setUp(open);
    tearDown(close);

    ScanRecord record(
      String code, {
      int seq = 1,
      ScanState state = ScanState.typed,
      Map<String, String> fields = const {},
      Map<String, String> labels = const {},
      String profile = 'Default',
    }) =>
        ScanRecord(
          pcId: pcId,
          seq: seq,
          code: code,
          format: 'qr',
          capturedAt: DateTime(2026, 12, 22, 10, 20, seq, 5),
          state: state,
          batch: 3,
          fields: fields,
          labels: labels,
          profileName: profile,
        );

    test('the guard covers line breaks and full-width signs, and can be switched off', () {
      for (final value in ['\nx', '\uff1d1+1', '\uff0b34', '\uff0d5', '\uff20cmd']) {
        final quoted = value.contains('\n') ? '"' : '';
        expect(csvRecord([value], ',', guard: true), "$quoted'$value$quoted\r\n",
            reason: value);
        expect(csvRecord([value], ',', guard: false), '$quoted$value$quoted\r\n',
            reason: value);
      }
    });

    test('every state, one column per field label across profiles', () {
      final csv = historyCsv(
        [
          record('B', seq: 2, state: ScanState.discarded, fields: {'n': '-4'}, labels: {'n': 'Lot'}),
          record('A,"1"',
              seq: 1,
              state: ScanState.unsent,
              profile: 'Stock',
              fields: {'lot': 'A7', 'x': '', 'other': 'same'},
              labels: {'lot': 'Lot', 'x': 'Shelf', 'other': 'Lot'}),
          record('=C', seq: 3, state: ScanState.failed),
        ],
        pcNames: {pcId: 'Office;PC'},
        separator: ',',
        guard: true,
      );
      final at = rfc3339Local(DateTime(2026, 12, 22, 10, 20, 1, 5));
      expect(csv.split('\r\n'), [
        'scanned_at,code,format,pc,profile,status,batch,Lot,Shelf,Lot',
        '$at,"A,""1""",qr,"Office;PC",Stock,unsent,3,A7,,same',
        '${at.replaceFirst(':01.', ':02.')},B,qr,"Office;PC",Default,discarded,3,\'-4,,',
        '${at.replaceFirst(':01.', ':03.')},\'=C,qr,"Office;PC",Default,failed,3,,,',
        '',
      ]);
      final plain = historyCsv([record('=1')], pcNames: {}, separator: ';', guard: false);
      expect(plain.split('\r\n')[1].split(';').sublist(1, 3), ['=1', 'qr']);
    });

    test('times are local with their offset', () {
      final t = DateTime(2026, 7, 1, 9, 8, 7, 6);
      final text = rfc3339Local(t);
      expect(text, matches(RegExp(r'^2026-07-01T09:08:07\.006[+-]\d\d:\d\d$')));
      expect(DateTime.parse(text), t.toUtc());
    });

    test('the separator follows the language unless set', () async {
      final s = app.settings;
      expect((s.separatorFor('en'), s.separatorFor('es')), (',', ';'));
      await s.set('csv_separator', 'semicolon');
      expect(s.separatorFor('en'), ';');
      await s.set('csv_separator', 'comma');
      expect(s.separatorFor('es'), ',');
    });

    test('the file has a byte order mark and is deleted when no longer needed', () async {
      final exporter = app.exporter;
      await exporter.export('a.csv', 'código\r\n');
      final (path, bytes) = shared.single;
      expect(bytes.sublist(0, 3), [0xEF, 0xBB, 0xBF]);
      expect(utf8.decode(bytes.sublist(3)), 'código\r\n');
      expect(File(path).existsSync(), isTrue, reason: 'the receiving app may still read it');

      // Android's share sheet keeps a copy of its own.
      final copy = File('${cache.path}/share_plus/a.csv');
      await copy.create(recursive: true);
      await exporter.clear(olderThan: exportLifetime);
      expect(File(path).existsSync(), isTrue);
      await File(path).setLastModified(DateTime.now().subtract(exportLifetime * 2));
      await exporter.clear(olderThan: exportLifetime);
      expect(File(path).existsSync(), isFalse);
      expect(copy.existsSync(), isTrue);

      await exporter.export('b.csv', 'x');
      expect(copy.existsSync(), isFalse, reason: 'the next export removes what is left');
      await app.deleteHistory();
      expect(File(shared.last.$1).existsSync(), isFalse, reason: 'so does clearing the history');

      dismiss = true;
      await exporter.export('c.csv', 'x');
      expect(File(shared.last.$1).existsSync(), isFalse, reason: 'nobody took it');
    });
  });

  testWidgets('a second export is kept for its own ten minutes', (tester) async {
    late Directory dir;
    await tester.runAsync(() async => dir = await Directory.systemTemp.createTemp('bb-expiry'));
    final files = <File>[];
    final exporter = Exporter(
      cacheDirectory: () async => dir,
      share: (path, _) async {
        files.add(File(path));
        return false;
      },
    );
    // The expiry runs on the test's clock and the file work in real time: give it its turns.
    Future<void> work() async {
      for (var i = 0; i < 30; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
        await tester.pump();
      }
    }

    unawaited(exporter.export('first.csv', 'x'));
    await work();
    await tester.pump(const Duration(minutes: 8));
    unawaited(exporter.export('second.csv', 'x'));
    await work();
    expect(files.last.existsSync(), isTrue);

    // Ten minutes after the first export.
    await tester.pump(const Duration(minutes: 2));
    await work();
    expect(files.last.existsSync(), isTrue, reason: 'the first export must not expire the second');

    // Ten minutes after the second one.
    await tester.pump(const Duration(minutes: 8));
    await work();
    expect(files.last.existsSync(), isFalse);

    exporter.dispose();
    await tester.runAsync(() => dir.delete(recursive: true));
  });

  group('screens', () {
    // SQLite answers in real time and the screen goes on in the test's clock: each query of a
    // chain needs a turn of both.
    Future<void> real(WidgetTester tester) async {
      for (var i = 0; i < 30; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
        await tester.pump(const Duration(milliseconds: 20));
      }
      await tester.pumpAndSettle();
    }

    Future<void> start(WidgetTester tester, Widget Function() home,
        {Future<void> Function()? data}) async {
      await tester.runAsync(() async {
        await open();
        await data?.call();
        await app.book!.load();
      });
      await tester.pumpWidget(MaterialApp(
        locale: const Locale('en'),
        supportedLocales: L.supportedLocales,
        localizationsDelegates: appLocalizationsDelegates,
        home: home(),
      ));
      await real(tester);
    }

    Future<void> stop(WidgetTester tester) async {
      await tester.pumpWidget(const SizedBox());
      await tester.runAsync(close);
    }

    /// Types in the search field and waits out the pause before the filter.
    Future<void> search(WidgetTester tester, String text) async {
      await tester.enterText(find.byType(TextField), text);
      await tester.pump(const Duration(milliseconds: 260));
      await tester.pumpAndSettle();
    }

    testWidgets('changes and keystrokes that come together are worked out once',
        (tester) async {
      late ScanRecord first;
      await start(tester, () => HistoryScreen(app: app), data: () async {
        first = await scan('ALPHA');
        await scan('BETA');
      });
      final screen = tester.state<HistoryScreenState>(find.byType(HistoryScreen));
      expect((screen.reads, screen.filterings), (1, 1));

      // The link comes and goes, and nothing was written: nothing is read again.
      app.book!.linkLost();
      await tester.pump(const Duration(milliseconds: 400));
      await real(tester);
      expect((screen.reads, screen.filterings), (1, 1));

      // Several changes in a row are one read.
      for (var i = 0; i < 5; i++) {
        await tester.runAsync(() => store.updateScan(first..state = ScanState.failed));
        app.book!.linkLost();
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect(screen.reads, 1, reason: 'still gathering them');
      await tester.pump(const Duration(milliseconds: 300));
      await real(tester);
      expect((screen.reads, screen.filterings), (2, 2));

      await tester.tap(find.text('Batch 1 · Office-PC'));
      await tester.pumpAndSettle();
      expect(screen.filterings, 2, reason: 'opening a batch filters nothing');

      for (final text in ['a', 'al', 'alp']) {
        await tester.enterText(find.byType(TextField), text);
        await tester.pump(const Duration(milliseconds: 100));
      }
      expect(find.text('BETA'), findsOneWidget, reason: 'still typing');
      expect(screen.filterings, 2);
      await tester.pump(const Duration(milliseconds: 250));
      await tester.pumpAndSettle();
      expect(find.text('BETA'), findsNothing);
      expect(find.text('ALPHA'), findsOneWidget);
      expect(screen.filterings, 3);
      await stop(tester);
    });

    testWidgets('history lists batches, filters and deletes one, keeping what is pending',
        (tester) async {
      await start(tester, () => HistoryScreen(app: app), data: () async {
        await scan('OLD-TYPED', batch: 0);
        await scan('OLD-HELD', batch: 0, state: ScanState.unsent);
        await scan('NEW-TYPED', batch: 1);
      });
      expect(find.text('Batch 1 · Office-PC'), findsOneWidget);
      expect(find.text('Earlier scans · Office-PC'), findsOneWidget);
      expect(find.text('NEW-TYPED'), findsNothing, reason: 'batches start closed');
      await tester.tap(find.text('Batch 1 · Office-PC'));
      await tester.pumpAndSettle();
      expect(find.text('NEW-TYPED'), findsOneWidget);

      await search(tester, 'held');
      expect(find.text('OLD-HELD'), findsOneWidget);
      expect(find.text('OLD-TYPED'), findsNothing);
      expect(find.text('Batch 1 · Office-PC'), findsNothing);
      await search(tester, '');

      await tester.tap(find.byKey(ValueKey('batch-menu-$pcId-0')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Delete batch'));
      await tester.pumpAndSettle();
      expect(find.textContaining('its codes can be scanned again'), findsNothing);
      await tester.tap(find.text('Delete'));
      await real(tester);
      expect(find.textContaining('1 scan deleted. 1 kept'), findsOneWidget);
      await tester.runAsync(() async => expect(await codes(), ['NEW-TYPED', 'OLD-HELD']));

      // The current batch says so before it goes.
      await tester.tap(find.byKey(const ValueKey('delete-all')));
      await tester.pumpAndSettle();
      expect(find.textContaining('its codes can be scanned again'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      await stop(tester);
    });

    testWidgets('a batch is exported whole, whatever the filter', (tester) async {
      await start(tester, () => HistoryScreen(app: app), data: () async {
        await scan('ONE');
        await scan('TWO', state: ScanState.discarded);
      });
      await search(tester, 'one');
      await tester.tap(find.byKey(ValueKey('batch-menu-$pcId-1')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Export CSV'));
      await real(tester);
      final text = utf8.decode(shared.single.$2.sublist(3));
      expect(text, contains(',ONE,qr,Office-PC,'));
      expect(text, contains(',TWO,qr,Office-PC,,discarded,1'));
      expect(shared.single.$1, endsWith('beepbridge_batch-1_2026-12-22.csv'));
      // The expiry timer of the export goes with the app.
      await stop(tester);
    });

    testWidgets('codes cleared from the history can be scanned again', (tester) async {
      await start(tester, () => ScannerScreen(app: app, camera: false), data: () async {
        await app.settings.set('duplicate_mode', DuplicateMode.neverInBatch);
        await scan('TWICE');
      });
      final guard = tester.state<ScannerScreenState>(find.byType(ScannerScreen)).guard;
      expect(guard.allow('TWICE', DateTime.now()), isFalse);
      await tester.runAsync(() => app.deleteHistory());
      await real(tester);
      expect(guard.allow('TWICE', DateTime.now().add(const Duration(seconds: 2))), isTrue);
      await stop(tester);
    });

    testWidgets('a shorter retention asks before it deletes', (tester) async {
      await start(tester, () => SettingsScreen(app: app), data: () async {
        await scan('OLD', daysAgo: 60, batch: 0);
      });
      Future<void> choose(String label) async {
        await tester.scrollUntilVisible(find.byKey(const ValueKey('retention')), 200);
        await tester.ensureVisible(find.byKey(const ValueKey('retention')));
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(const ValueKey('retention')));
        await tester.pumpAndSettle();
        await tester.tap(find.text(label).last);
        await real(tester);
      }

      await choose('30 days');
      expect(find.textContaining('older than 30 days'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await real(tester);
      expect(app.settings.retentionDays, 0);
      await tester.runAsync(() async => expect(await codes(), ['OLD']));

      await choose('30 days');
      await tester.tap(find.text('OK'));
      await real(tester);
      expect(app.settings.retentionDays, 30);
      await tester.runAsync(() async => expect(await codes(), isEmpty));
      await stop(tester);
    });
  });
}
