import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

String profilesJson(List<Map<String, Object?>> items) => jsonEncode(items);

Map<String, Object?> item(
  String id,
  String name, {
  List<Object?> fields = const [],
}) => {'id': id, 'name': name, 'before': [], 'after': [], 'fields': fields};

PcRecord pc({String? json, String active = 'default'}) => PcRecord(
  id: 'ab' * 16,
  name: 'Office-PC',
  publicKey: Uint8List(32),
  fingerprint: 'ABAB ABAB ABAB ABAB',
  addresses: ['192.168.1.20'],
  port: 47120,
  pairedAt: DateTime(2026),
  profilesJson: json,
  activeProfile: active,
);

void main() {
  sqfliteFfiInit();

  group('parseProfiles', () {
    test('no data gives only the built-in profile', () {
      expect(parseProfiles(null).map((p) => p.id), ['default']);
      expect(parseProfiles('').map((p) => p.id), ['default']);
    });

    test('garbage gives only the built-in profile', () {
      expect(parseProfiles('not json').map((p) => p.id), ['default']);
      expect(parseProfiles('{"a":1}').map((p) => p.id), ['default']);
      expect(parseProfiles('[{"name":"x"}]').map((p) => p.id), ['default']);
    });

    test('Default comes first and duplicates are dropped', () {
      final ps = parseProfiles(
        profilesJson([
          item('inv', 'Inventory'),
          item('default', 'Default'),
          item('inv', 'Again'),
        ]),
      );
      expect(ps.map((p) => p.id), ['default', 'inv']);
      expect(ps.last.name, 'Inventory');
    });

    test('profiles with fields this app cannot read are listed but not selectable', () {
      final ps = parseProfiles(
        profilesJson([
          item('default', 'Default'),
          item(
            'f',
            'With fields',
            fields: [
              {'id': 'qty'},
            ],
          ),
        ]),
      );
      expect(ps.firstWhere((p) => p.id == 'f').selectable, isFalse);
      expect(ps.firstWhere((p) => p.id == 'default').selectable, isTrue);
    });

    test('an empty name falls back to the ID', () {
      expect(parseProfiles(profilesJson([item('x', '  ')])).last.name, 'x');
    });
  });

  group('effective profile', () {
    final json = profilesJson([
      item('default', 'Default'),
      item('inv', 'Inventory'),
      item(
        'f',
        'Fields',
        fields: [
          {'id': 'q'},
        ],
      ),
    ]);

    test('the active profile is used when the PC offers it', () {
      expect(pc(json: json, active: 'inv').effectiveProfile.id, 'inv');
    });

    test('a missing or unusable active profile falls back to Default', () {
      expect(pc(json: json, active: 'gone').effectiveProfile.id, 'default');
      expect(pc(json: json, active: 'f').effectiveProfile.id, 'default');
      expect(pc(active: 'inv').effectiveProfile.id, 'default');
    });
  });

  group('selection and fallback', () {
    late Store store;
    late ScanBook book;

    setUp(() async {
      store = await Store.open(
        factory: databaseFactoryFfi,
        path: inMemoryDatabasePath,
      );
    });

    tearDown(() async {
      book.dispose();
      await store.close();
    });

    Future<void> start(PcRecord p) async {
      await store.savePc(p);
      book = ScanBook(
        store,
        p,
        receivedTimeout: const Duration(milliseconds: 50),
      );
      await book.load();
    }

    test('selection is saved per PC and stamped on each scan', () async {
      final json = profilesJson([
        item('default', 'Default'),
        item('inv', 'Inventory'),
      ]);
      final p = pc(json: json);
      await start(p);
      expect(await book.selectProfile('inv'), isTrue);
      final s = await book.capture('A', 'qr');
      expect(s.profile, 'inv');
      expect((await store.scan(p.id, s.seq))!.profile, 'inv');
      expect((await store.pcs()).single.activeProfile, 'inv');
    });

    test('a scan keeps the profile it was captured with', () async {
      final json = profilesJson([
        item('default', 'Default'),
        item('inv', 'Inventory'),
      ]);
      await start(pc(json: json));
      await book.selectProfile('inv');
      final a = await book.capture('A', 'qr');
      await book.selectProfile('default');
      final b = await book.capture('B', 'qr');
      expect([a.profile, b.profile], ['inv', 'default']);
    });

    test(
      'profiles the PC does not offer or with unreadable fields cannot be selected',
      () async {
        final json = profilesJson([
          item('default', 'Default'),
          item(
            'f',
            'Fields',
            fields: [
              {'id': 'q'},
            ],
          ),
        ]);
        await start(pc(json: json));
        expect(await book.selectProfile('nope'), isFalse);
        expect(await book.selectProfile('f'), isFalse);
        expect(book.profile.id, 'default');
      },
    );

    test('when the PC removes the active profile, new scans use Default and the user is told once', () async {
      final json = profilesJson([
        item('default', 'Default'),
        item('inv', 'Inventory'),
      ]);
      final p = pc(json: json, active: 'inv');
      await start(p);
      final gone = <String>[];
      final sub = book.profileGone.listen(gone.add);
      p.profilesJson = profilesJson([item('default', 'Default')]);
      await book.profilesUpdated();
      await book.profilesUpdated();
      await Future<void>.delayed(Duration.zero);
      await sub.cancel();
      expect(gone, ['Inventory']);
      expect(book.profile.id, 'default');
      expect((await store.pcs()).single.activeProfile, 'default');
      expect((await book.capture('A', 'qr')).profile, 'default');
    });

    test('an edit that keeps the profile does not reset the choice', () async {
      final json = profilesJson([
        item('default', 'Default'),
        item('inv', 'Inventory'),
      ]);
      final p = pc(json: json, active: 'inv');
      await start(p);
      p.profilesJson = profilesJson([
        item('default', 'Default'),
        item('inv', 'Renamed'),
      ]);
      await book.profilesUpdated();
      expect(book.profile.name, 'Renamed');
      expect(p.activeProfile, 'inv');
    });

    test('pairing again keeps the profile choice', () async {
      final json = profilesJson([
        item('default', 'Default'),
        item('inv', 'Inventory'),
      ]);
      final p = pc(json: json, active: 'inv');
      await start(p);
      await store.savePc(pc());
      expect((await store.pcs()).single.activeProfile, 'inv');
    });
  });

  test('upgrading a version 1 database keeps its data and adds the profile columns', () async {
    final dir = await Directory.systemTemp.createTemp('bb-mig');
    addTearDown(() => dir.delete(recursive: true));
    final path = '${dir.path}/beepbridge.db';

    // The schema exactly as version 1 created it, with one PC and one scan.
    final old = await databaseFactoryFfi.openDatabase(
      path,
      options: OpenDatabaseOptions(
        version: 1,
        onCreate: (db, _) async {
          await db.execute(
            'CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL)',
          );
          await db.execute('''
            CREATE TABLE pcs (
              id TEXT PRIMARY KEY, name TEXT NOT NULL, local_name TEXT, public_key BLOB NOT NULL,
              fingerprint TEXT NOT NULL, addresses TEXT NOT NULL, port INTEGER NOT NULL,
              last_address TEXT, paired_at INTEGER NOT NULL, next_seq INTEGER NOT NULL,
              profiles_rev INTEGER NOT NULL, profiles_json TEXT
            )''');
          await db.execute('''
            CREATE TABLE scans (
              pc_id TEXT NOT NULL, seq INTEGER NOT NULL, code TEXT NOT NULL, format TEXT NOT NULL,
              captured_at INTEGER NOT NULL, state TEXT NOT NULL, reason TEXT,
              updated_at INTEGER NOT NULL, PRIMARY KEY (pc_id, seq)
            )''');
          await db.execute('CREATE INDEX scans_state ON scans (pc_id, state)');
        },
      ),
    );
    await old.insert('pcs', {
      'id': 'ab' * 16,
      'name': 'Office-PC',
      'public_key': Uint8List(32),
      'fingerprint': 'ABAB',
      'addresses': '["192.168.1.20"]',
      'port': 47120,
      'paired_at': 1,
      'next_seq': 8,
      'profiles_rev': 0,
    });
    await old.insert('scans', {
      'pc_id': 'ab' * 16,
      'seq': 7,
      'code': 'OLD',
      'format': 'qr',
      'captured_at': 1,
      'state': 'sent',
      'updated_at': 1,
    });
    await old.close();

    final store = await Store.open(factory: databaseFactoryFfi, path: path);
    final pcs = await store.pcs();
    expect(pcs.single.nextSeq, 8);
    expect(pcs.single.activeProfile, 'default');
    final scan = await store.scan('ab' * 16, 7);
    expect(scan!.code, 'OLD');
    expect(scan.state, ScanState.sent);
    expect(scan.profile, 'default');
    final fresh = await store.capture(
      'ab' * 16,
      'NEW',
      'qr',
      DateTime(2026),
      profile: 'inv',
    );
    expect(fresh.seq, 8);
    expect((await store.scan('ab' * 16, 8))!.profile, 'inv');
    await store.close();
  });
}
