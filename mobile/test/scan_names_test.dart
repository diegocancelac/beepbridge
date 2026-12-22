// What each scan keeps of its profile (SPEC §9.5): the names survive changes on the PC, and
// scans from before are named on upgrade.

import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:beepbridge/src/ui/texts.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

final pcId = 'ab' * 16;

PcRecord pc() => PcRecord(
      id: pcId,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'ABAB ABAB ABAB ABAB',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
      profilesJson: '[{"id":"inv","name":"Inventory","fields":['
          '{"id":"lot","label":"Lot","type":"text","mode":"batch"},'
          '{"id":"qty","label":"Quantity","type":"number","mode":"each"}]}]',
      activeProfile: 'inv',
    );

void main() {
  sqfliteFfiInit();

  test('labels and profile name survive a rename or deletion on the PC, and a resend', () async {
    final store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    addTearDown(store.close);
    await store.savePc(pc());
    final book = ScanBook(store, pc());
    addTearDown(book.dispose);
    await book.load();

    await book.setBatchValues(book.profile, {'lot': 'A7'});
    final s = await book.capture('C-1', 'qr', each: {'qty': '3'});
    expect(s.profileName, 'Inventory');
    expect(s.labels, {'lot': 'Lot', 'qty': 'Quantity'});

    await book.applyStatuses([(s.seq, 'uncertain', 'crashed')]);
    book.pc.profilesJson = '[{"id":"inv","name":"Stock","fields":[]}]';
    await book.profilesUpdated();
    final resent = (await book.resend(s.seq))!;
    final stored = (await store.scan(pcId, resent.seq))!;
    expect(stored.profileName, 'Inventory');
    expect(fieldSummary(stored), 'Lot: A7 · Quantity: 3');

    book.pc.profilesJson = '[]';
    await book.profilesUpdated();
    expect(fieldSummary((await store.scan(pcId, s.seq))!), 'Lot: A7 · Quantity: 3');
  });

  test('upgrading a version 5 database names the old scans with what is known', () async {
    final dir = await Directory.systemTemp.createTemp('bb-v5');
    addTearDown(() => dir.delete(recursive: true));
    final path = '${dir.path}/beepbridge.db';
    // The schema exactly as version 5 created it.
    final old = await databaseFactoryFfi.openDatabase(
      path,
      options: OpenDatabaseOptions(
        version: 5,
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
              batch INTEGER NOT NULL DEFAULT 0, resent_of INTEGER,
              fields TEXT NOT NULL DEFAULT '{}', PRIMARY KEY (pc_id, seq)
            )''');
          await db.execute('CREATE INDEX scans_state ON scans (pc_id, state)');
        },
      ),
    );
    await old.insert('pcs', {
      'id': pcId,
      'name': 'Office-PC',
      'public_key': Uint8List(32),
      'fingerprint': 'ABAB',
      'addresses': '[]',
      'port': 47120,
      'paired_at': 1,
      'next_seq': 8,
      'profiles_rev': 3,
      // A field of a kind this app does not ask for still has a name.
      'profiles_json': '[{"id":"inv","name":"Inventory","fields":['
          '{"id":"lot","label":"Lot","type":"text","mode":"batch"},'
          '{"id":"when","label":"Date","type":"date","mode":"each"}]}]',
    });
    final rows = {
      4: ('inv', '{"lot":"A","when":"x","gone":"y"}'),
      5: ('deleted', '{"lot":"B"}'),
      6: ('default', '{}'),
    };
    for (final MapEntry(key: seq, value: (profile, fields)) in rows.entries) {
      await old.insert('scans', {
        'pc_id': pcId,
        'seq': seq,
        'code': 'CODE-$seq',
        'format': 'qr',
        'captured_at': seq,
        'state': seq == 5 ? 'unsent' : 'typed',
        'updated_at': seq,
        'profile': profile,
        'fields': fields,
      });
    }
    await old.close();

    final upgraded = await Store.open(factory: databaseFactoryFfi, path: path);
    addTearDown(upgraded.close);
    final history = {for (final s in await upgraded.recent(pcId)) s.seq: s};
    expect(history[4]!.profileName, 'Inventory');
    expect(history[4]!.labels, {'lot': 'Lot', 'when': 'Date'});
    expect(fieldSummary(history[4]!), 'Lot: A · Date: x · gone: y');
    expect((history[5]!.profileName, fieldSummary(history[5]!)), ('deleted', 'lot: B'));
    expect(history[5]!.state, ScanState.unsent);
    expect(history[6]!.profileName, 'Default');
    expect((await upgraded.pcs()).single.nextSeq, 8);
  });
}
