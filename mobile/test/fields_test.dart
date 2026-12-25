// Fields (SPEC §8) below the UI: definitions, rules, storage and the scan book.

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

Map<String, Object?> lot = {'id': 'lot', 'label': 'Lot', 'type': 'text', 'mode': 'batch', 'required': true};
Map<String, Object?> shelf = {
  'id': 'shelf',
  'label': 'Shelf',
  'type': 'choice',
  'mode': 'batch',
  'options': ['A', 'B'],
};
Map<String, Object?> qty = {
  'id': 'qty',
  'label': 'Quantity',
  'type': 'number',
  'mode': 'each',
  'required': true,
  'default': '1',
};

String profiles([List<Map<String, Object?>>? fields]) => jsonEncode([
      {'id': 'default', 'name': 'Default', 'fields': []},
      {'id': 'inv', 'name': 'Inventory', 'fields': fields ?? [lot, shelf, qty]},
    ]);

PcRecord pc({String? json}) => PcRecord(
      id: 'ab' * 16,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'ABAB ABAB ABAB ABAB',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
      profilesJson: json ?? profiles(),
      activeProfile: 'inv',
    );

void main() {
  sqfliteFfiInit();

  group('definitions', () {
    test('are read from the profiles of the PC', () {
      final p = parseProfiles(profiles()).last;
      expect(p.selectable, isTrue);
      expect(p.batchFields.map((f) => f.id), ['lot', 'shelf']);
      final each = p.eachFields.single;
      expect((each.type, each.required, each.defaultValue), (FieldType.number, true, '1'));
      expect(p.batchFields.last.options, ['A', 'B']);
    });

    test('a kind of field this app does not know makes the profile not selectable', () {
      for (final odd in [
        {...qty, 'type': 'date'},
        {...qty, 'mode': 'hourly'},
        {...shelf, 'options': <String>[]},
      ]) {
        expect(parseProfiles(profiles([odd])).last.selectable, isFalse, reason: '$odd');
      }
    });

    test('compare by value, to tell whether the PC changed them', () {
      List<PhoneField> read([List<Map<String, Object?>>? f]) => parseProfiles(profiles(f)).last.fields;
      expect(read(), read());
      expect(read([{...shelf, 'options': ['A']}]), isNot(read([shelf])));
      expect(read([{...qty, 'required': false}]), isNot(read([qty])));
    });
  });

  group('values', () {
    PhoneField field(Map<String, Object?> raw) => PhoneField.parse(raw)!;

    test('required means something that can be seen', () {
      for (final blank in ['', '  ', '\n', '\t\r\n', '\u2028']) {
        expect(fieldError(field(lot), blank), FieldError.required, reason: jsonEncode(blank));
        expect(fieldError(field(shelf), blank), isNull, reason: 'optional');
      }
      expect(fieldError(field(lot), 'A7'), isNull);
    });

    test('numbers, choices and length', () {
      for (final ok in ['0', '-3', '2.5', '2,5', ' 7 ']) {
        expect(fieldError(field(qty), ok), isNull, reason: ok);
      }
      for (final bad in ['one', '1.', ',5', '1e3', '+1', '1.000,5']) {
        expect(fieldError(field(qty), bad), FieldError.number, reason: bad);
      }
      expect(fieldError(field(shelf), 'C'), FieldError.choice);
      expect(fieldError(field(lot), 'x' * (maxFieldChars + 1)), FieldError.tooLong);
      expect(fieldError(field(lot), 'x' * maxFieldChars), isNull);
    });
  });

  group('duplicate guard around the sheet', () {
    DateTime at(int ms) => DateTime(2026).add(Duration(milliseconds: ms));

    test('a label still in view after its sheet is not scanned again', () {
      for (final mode in DuplicateMode.values) {
        final g = DuplicateGuard(mode: mode);
        expect(g.allow('A', at(0)), isTrue);
        // The sheet takes a while; the camera is not asked meanwhile.
        g.settle('A', at(20000));
        expect(g.allow('A', at(20100)), isFalse, reason: mode.name);
      }
    });

    test('a discarded scan can be taken again only once the label has left the frame', () {
      for (final mode in DuplicateMode.values) {
        final g = DuplicateGuard(mode: mode);
        expect(g.allow('A', at(0)), isTrue);
        g.dismiss('A', at(20000));
        expect(g.allow('A', at(20100)), isFalse, reason: mode.name);
        expect(g.allow('A', at(20200)), isFalse, reason: mode.name);
        expect(g.allow('A', at(22000)), isTrue, reason: mode.name);
      }
    });

    test('discarding does not forget a code stored earlier in the batch', () {
      final g = DuplicateGuard(mode: DuplicateMode.neverInBatch)..primeBatch(['A']);
      g.dismiss('A', at(0));
      expect(g.allow('A', at(5000)), isFalse);
    });
  });

  group('scan book', () {
    late Directory dir;
    late Store store;
    late ScanBook book;
    final written = <ScanRecord>[];

    Future<void> open({bool save = false, String? json}) async {
      store = await Store.open(factory: databaseFactoryFfi, path: '${dir.path}/bb.db');
      if (save) await store.savePc(pc(json: json));
      book = ScanBook(store, (await store.pcs()).single, graceWindow: () => const Duration(minutes: 1));
      await book.load();
    }

    /// The app is closed and opened again.
    Future<void> restart() async {
      book.dispose();
      await store.close();
      await open();
    }

    void goOnline() {
      book.linkState('armed', null, 0, const []);
      book.linkReady((s, {release}) {
        written.add(s.copy());
        return true;
      });
    }

    setUp(() async {
      written.clear();
      dir = await Directory.systemTemp.createTemp('bb-fields');
      await open(save: true);
    });

    tearDown(() async {
      book.dispose();
      await store.close();
      await dir.delete(recursive: true);
    });

    Future<void> fillBatch({String lotValue = 'L1', String shelfValue = ''}) =>
        book.setBatchValues(book.profile, {'lot': lotValue, 'shelf': shelfValue});

    test('nothing is stored until every field has a value that fits', () async {
      final events = <FeedbackEvent>[];
      final sub = book.feedback.listen(events.add);
      // No batch values yet.
      expect(book.needsBatchValues, isTrue);
      await expectLater(book.capture('A', 'qr', each: {'qty': '1'}), throwsA(isA<FieldsIncomplete>()));
      await fillBatch();
      for (final each in [
        <String, String>{},
        {'qty': ''},
        {'qty': 'many'},
      ]) {
        await expectLater(book.capture('A', 'qr', each: each), throwsA(isA<FieldsIncomplete>()));
      }
      await Future<void>.delayed(Duration.zero);
      await sub.cancel();
      expect(await store.nextSeq(pc().id), 1, reason: 'no seq was used up');
      expect(book.recent, isEmpty);
      expect(events, isEmpty);
    });

    test('values are saved with the scan and go with it when sent after a restart', () async {
      await fillBatch(shelfValue: 'B');
      final s = await book.capture('A', 'qr', each: {'qty': '3'});
      expect(s.state, ScanState.unsent);
      expect(s.fields, {'lot': 'L1', 'shelf': 'B', 'qty': '3'});

      await restart();
      expect(book.backlog.single.fields, s.fields);
      goOnline();
      // From before the restart: only by hand.
      await book.release();
      expect(written.single.fields, s.fields);
    });

    test('a change of a batch field leaves the scans already taken alone', () async {
      await fillBatch(lotValue: 'OLD');
      final a = await book.capture('A', 'qr', each: {'qty': '1'});
      await fillBatch(lotValue: 'NEW');
      final b = await book.capture('B', 'qr', each: {'qty': '2'});
      expect((await store.scan(pc().id, a.seq))!.fields['lot'], 'OLD');
      expect(b.fields['lot'], 'NEW');
    });

    test('batch values live for the batch, restarts included', () async {
      await fillBatch();
      await restart();
      expect(book.batchValues(), {'lot': 'L1', 'shelf': ''});
      expect(book.needsBatchValues, isFalse);
      await book.newBatch();
      expect(book.batchValues(), isEmpty);
      expect(book.needsBatchValues, isTrue);
      expect(book.lastValue('inv', 'lot'), 'L1', reason: 'still suggested');
      await restart();
      expect(book.batchValues(), isEmpty);
      expect(book.lastValue('inv', 'lot'), 'L1');
    });

    test('the last value of a field is remembered, an empty one is not', () async {
      await fillBatch(shelfValue: 'A');
      await book.capture('A', 'qr', each: {'qty': '4'});
      expect(book.lastValue('inv', 'qty'), '4');
      await fillBatch(shelfValue: '');
      expect(book.lastValue('inv', 'shelf'), 'A');
    });

    test('a batch value the PC no longer accepts is asked again', () async {
      await fillBatch(shelfValue: 'B');
      book.pc.profilesJson = profiles([
        lot,
        {...shelf, 'options': ['A']},
        qty,
      ]);
      await book.profilesUpdated();
      expect(book.batchValues(), {'lot': 'L1'});
      expect(book.needsBatchValues, isTrue);
      await expectLater(book.capture('A', 'qr', each: {'qty': '1'}), throwsA(isA<FieldsIncomplete>()));
    });

    test('scans already queued keep their values when the profile changes', () async {
      await fillBatch();
      final s = await book.capture('A', 'qr', each: {'qty': '5'});
      book.pc.profilesJson = profiles([]);
      await book.profilesUpdated();
      // The PC decides what to type; the phone sends what it was given.
      goOnline();
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(written.single.fields, s.fields);
    });

    test('Resend carries the values of the original, not the current ones', () async {
      await fillBatch(lotValue: 'OLD');
      goOnline();
      final s = await book.capture('A', 'qr', each: {'qty': '2'});
      await book.applyStatuses([(s.seq, 'uncertain', 'focus_changed')]);
      await fillBatch(lotValue: 'NEW');
      final again = (await book.resend(s.seq))!;
      expect(again.fields, {'lot': 'OLD', 'shelf': '', 'qty': '2'});
      expect((await store.scan(pc().id, again.seq))!.fields, again.fields);
    });

    test('forgetting the PC removes the values kept for it', () async {
      await fillBatch();
      await store.forgetPc(pc().id);
      final keys = (await store.readSettings()).keys;
      expect(keys.where((k) => k.contains(pc().id)), isEmpty);
    });
  });

  test('upgrading a version 4 database keeps the queue, the history and next_seq', () async {
    final dir = await Directory.systemTemp.createTemp('bb-v4');
    addTearDown(() => dir.delete(recursive: true));
    final path = '${dir.path}/beepbridge.db';

    // The schema exactly as version 4 created it.
    final old = await databaseFactoryFfi.openDatabase(
      path,
      options: OpenDatabaseOptions(
        version: 4,
        onCreate: (db, _) async {
          await db.execute('CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)');
          await db.execute('''
            CREATE TABLE pcs (
              id TEXT PRIMARY KEY,
              name TEXT NOT NULL,
              local_name TEXT,
              public_key BLOB NOT NULL,
              fingerprint TEXT NOT NULL,
              addresses TEXT NOT NULL,
              port INTEGER NOT NULL,
              last_address TEXT,
              paired_at INTEGER NOT NULL,
              next_seq INTEGER NOT NULL,
              profiles_rev INTEGER NOT NULL,
              profiles_json TEXT,
              active_profile TEXT NOT NULL DEFAULT 'default'
            )''');
          await db.execute('''
            CREATE TABLE scans (
              pc_id TEXT NOT NULL,
              seq INTEGER NOT NULL,
              code TEXT NOT NULL,
              format TEXT NOT NULL,
              captured_at INTEGER NOT NULL,
              state TEXT NOT NULL,
              reason TEXT,
              updated_at INTEGER NOT NULL,
              profile TEXT NOT NULL DEFAULT 'default',
              batch INTEGER NOT NULL DEFAULT 0,
              resent_of INTEGER,
              PRIMARY KEY (pc_id, seq)
            )''');
          await db.execute('CREATE INDEX scans_state ON scans (pc_id, state)');
        },
      ),
    );
    final id = 'ab' * 16;
    await old.insert('pcs', {
      'id': id,
      'name': 'Office-PC',
      'public_key': Uint8List(32),
      'fingerprint': 'ABAB',
      'addresses': '["192.168.1.20"]',
      'port': 47120,
      'paired_at': 1,
      'next_seq': 12,
      'profiles_rev': 3,
      'active_profile': 'inv',
    });
    await old.insert('kv', {'key': 'batch:$id', 'value': '3'});
    const states = {7: 'typed', 8: 'uncertain', 9: 'sent', 10: 'unsent', 11: 'unsent'};
    for (final e in states.entries) {
      await old.insert('scans', {
        'pc_id': id,
        'seq': e.key,
        'code': 'CODE-${e.key}',
        'format': 'qr',
        'captured_at': e.key,
        'state': e.value,
        'updated_at': e.key,
        'batch': 3,
        'profile': 'inv',
        'resent_of': e.key == 11 ? 8 : null,
      });
    }
    await old.close();

    final store = await Store.open(factory: databaseFactoryFfi, path: path);
    final pcs = await store.pcs();
    expect((pcs.single.nextSeq, pcs.single.activeProfile), (12, 'inv'));
    final history = await store.recent(id);
    expect([for (final s in history) (s.seq, s.state.name, s.code, s.batch)], [
      for (final seq in [11, 10, 9, 8, 7]) (seq, states[seq], 'CODE-$seq', 3),
    ]);
    expect(history.every((s) => s.fields.isEmpty), isTrue);
    expect(history.first.resentOf, 8);
    expect((await store.openScans(id)).map((s) => s.seq), [9, 10, 11], reason: 'the queue');
    expect((await store.readSettings())['batch:$id'], '3');
    final next = await store.capture(id, 'NEW', 'qr', DateTime(2026), fields: {'lot': 'L'});
    expect(next.seq, 12);
    expect((await store.scan(id, 12))!.fields, {'lot': 'L'});
    await store.close();
  });
}
