// SQLite storage: settings, paired PCs and scans (SPEC §9.4). Excluded from OS backups.

import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite/sqflite.dart';

import 'history.dart';
import 'model.dart';

class Store {
  Store._(this._db);

  final Database _db;

  static const _version = 6;

  /// AppDelegate.swift.
  static const _storage = MethodChannel('cc.diegocancela.beepbridge/storage');

  static Future<Store> open({DatabaseFactory? factory, String? path}) async {
    final f = factory ?? databaseFactory;
    final dbPath = path ?? p.join(await _directory(f), 'beepbridge.db');
    final db = await f.openDatabase(
      dbPath,
      options: OpenDatabaseOptions(
        version: _version,
        onUpgrade: (db, from, to) async {
          // One `if` per schema version.
          if (from < 2) {
            await db.execute("ALTER TABLE pcs ADD COLUMN active_profile TEXT NOT NULL DEFAULT 'default'");
            await db.execute("ALTER TABLE scans ADD COLUMN profile TEXT NOT NULL DEFAULT 'default'");
          }
          if (from < 3) {
            await db.execute('ALTER TABLE scans ADD COLUMN batch INTEGER NOT NULL DEFAULT 0');
          }
          if (from < 4) {
            await db.execute('ALTER TABLE scans ADD COLUMN resent_of INTEGER');
          }
          if (from < 5) {
            await db.execute("ALTER TABLE scans ADD COLUMN fields TEXT NOT NULL DEFAULT '{}'");
          }
          if (from < 6) {
            await db.execute("ALTER TABLE scans ADD COLUMN profile_name TEXT NOT NULL DEFAULT ''");
            await db.execute("ALTER TABLE scans ADD COLUMN labels TEXT NOT NULL DEFAULT '{}'");
            await _fillNames(db);
          }
        },
        onConfigure: (db) async {
          // A scan state must survive a crash right after it is written (SPEC §6.5).
          await db.rawQuery('PRAGMA journal_mode=WAL');
          await db.rawQuery('PRAGMA synchronous=FULL');
        },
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
              fields TEXT NOT NULL DEFAULT '{}',
              profile_name TEXT NOT NULL DEFAULT '',
              labels TEXT NOT NULL DEFAULT '{}',
              PRIMARY KEY (pc_id, seq)
            )''');
          await db.execute('CREATE INDEX scans_state ON scans (pc_id, state)');
        },
      ),
    );
    return Store._(db);
  }

  /// Where the database goes. On Android the app's manifest keeps it out of backups. iOS
  /// backs up Documents, where sqflite puts databases, so there the app asks for a folder
  /// that is marked as excluded before anything is opened in it. No fallback: a second,
  /// backed up database would be worse than not starting.
  static Future<String> _directory(DatabaseFactory f) async {
    if (defaultTargetPlatform == TargetPlatform.iOS) {
      return (await _storage.invokeMethod<String>('databaseDirectory'))!;
    }
    return f.getDatabasesPath();
  }

  /// Gives the scans from before schema 6 the profile name and field labels their PC has
  /// cached now: the best there is. What it no longer has keeps its ID.
  static Future<void> _fillNames(Database db) async {
    final batch = db.batch();
    for (final pc in await db.query('pcs', columns: ['id', 'profiles_json'])) {
      final known = profileNames(pc['profiles_json'] as String?);
      final rows = await db.query('scans',
          columns: ['seq', 'profile', 'fields'], where: 'pc_id = ?', whereArgs: [pc['id']]);
      for (final r in rows) {
        final id = r['profile']! as String;
        final values = jsonDecode(r['fields']! as String) as Map<String, dynamic>;
        final profile = known[id];
        batch.update(
          'scans',
          {
            'profile_name': profile?.name ?? (id == defaultProfileId ? 'Default' : id),
            'labels': jsonEncode({
              for (final e in (profile?.labels ?? const <String, String>{}).entries)
                if (values.containsKey(e.key)) e.key: e.value,
            }),
          },
          where: 'pc_id = ? AND seq = ?',
          whereArgs: [pc['id'], r['seq']],
        );
      }
    }
    await batch.commit(noResult: true);
  }

  Future<void> close() => _db.close();

  // Settings -----------------------------------------------------------------------------

  Future<Map<String, String>> readSettings() async {
    final rows = await _db.query('kv');
    return {for (final r in rows) r['key']! as String: r['value']! as String};
  }

  Future<void> deleteSetting(String key) =>
      _db.delete('kv', where: 'key = ?', whereArgs: [key]);

  Future<void> writeSetting(String key, String value) => _db.insert(
        'kv',
        {'key': key, 'value': value},
        conflictAlgorithm: ConflictAlgorithm.replace,
      );

  // PCs ----------------------------------------------------------------------------------

  Future<List<PcRecord>> pcs() async {
    final rows = await _db.query('pcs', orderBy: 'paired_at');
    return rows.map(_pcFrom).toList();
  }

  /// Stores a PC after pairing. Pairing a PC that is already known keeps its `next_seq`
  /// (the scans table is keyed by it) and turns sent-unconfirmed scans into `uncertain`:
  /// the PC forgets this phone's ledger when it pairs again, so it can no longer say
  /// whether they were typed (SPEC §6.5).
  Future<void> savePc(PcRecord pc) => _db.transaction((t) async {
        final known = await t.query('pcs',
            columns: ['next_seq', 'active_profile'], where: 'id = ?', whereArgs: [pc.id]);
        var nextSeq = pc.nextSeq;
        var activeProfile = pc.activeProfile;
        if (known.isNotEmpty) {
          nextSeq = known.first['next_seq']! as int;
          activeProfile = known.first['active_profile']! as String;
          await t.update(
            'scans',
            {
              'state': ScanState.uncertain.name,
              'reason': 'purged',
              'updated_at': DateTime.now().millisecondsSinceEpoch,
            },
            where: "pc_id = ? AND state IN ('sent', 'queued')",
            whereArgs: [pc.id],
          );
        }
        await t.insert(
          'pcs',
          {
            'id': pc.id,
            'name': pc.name,
            'local_name': pc.localName,
            'public_key': pc.publicKey,
            'fingerprint': pc.fingerprint,
            'addresses': jsonEncode(pc.addresses),
            'port': pc.port,
            'last_address': pc.lastAddress,
            'paired_at': pc.pairedAt.millisecondsSinceEpoch,
            'next_seq': nextSeq,
            'profiles_rev': pc.profilesRev,
            'profiles_json': pc.profilesJson,
            'active_profile': activeProfile,
          },
          conflictAlgorithm: ConflictAlgorithm.replace,
        );
      });

  /// Updates the PC's descriptive fields without touching `next_seq`.
  Future<void> updatePcInfo(PcRecord pc) => _db.update(
        'pcs',
        {
          'name': pc.name,
          'local_name': pc.localName,
          'addresses': jsonEncode(pc.addresses),
          'port': pc.port,
          'last_address': pc.lastAddress,
          'profiles_rev': pc.profilesRev,
          'profiles_json': pc.profilesJson,
          'active_profile': pc.activeProfile,
        },
        where: 'id = ?',
        whereArgs: [pc.id],
      );

  /// Deletes the PC, its key and its scans.
  Future<void> forgetPc(String id) => _db.transaction((t) async {
        await t.delete('scans', where: 'pc_id = ?', whereArgs: [id]);
        await t.delete('pcs', where: 'id = ?', whereArgs: [id]);
        for (final key in [batchKey(id), batchValuesKey(id), lastValuesKey(id)]) {
          await t.delete('kv', where: 'key = ?', whereArgs: [key]);
        }
      });

  PcRecord _pcFrom(Map<String, Object?> r) => PcRecord(
        id: r['id']! as String,
        name: r['name']! as String,
        localName: r['local_name'] as String?,
        publicKey: Uint8List.fromList(r['public_key']! as List<int>),
        fingerprint: r['fingerprint']! as String,
        addresses: (jsonDecode(r['addresses']! as String) as List).cast<String>(),
        port: r['port']! as int,
        lastAddress: r['last_address'] as String?,
        pairedAt: DateTime.fromMillisecondsSinceEpoch(r['paired_at']! as int),
        nextSeq: r['next_seq']! as int,
        profilesRev: r['profiles_rev']! as int,
        profilesJson: r['profiles_json'] as String?,
        activeProfile: r['active_profile']! as String,
      );

  // Scans --------------------------------------------------------------------------------

  /// Stores a new scan as [ScanState.unsent] with the PC's next `seq`, and advances the
  /// counter in the same transaction, before the scan is shown as captured.
  Future<ScanRecord> capture(
    String pcId,
    String code,
    String format,
    DateTime at, {
    String profile = defaultProfileId,
    int batch = 0,
    int? resentOf,
    Map<String, String> fields = const {},
    String profileName = '',
    Map<String, String> labels = const {},
  }) =>
      _db.transaction((t) async {
        final rows = await t.query('pcs', columns: ['next_seq'], where: 'id = ?', whereArgs: [pcId]);
        if (rows.isEmpty) throw StateError('unknown PC');
        final seq = rows.first['next_seq']! as int;
        final s = ScanRecord(
          pcId: pcId,
          seq: seq,
          code: code,
          format: format,
          capturedAt: at,
          state: ScanState.unsent,
          profile: profile,
          batch: batch,
          resentOf: resentOf,
          fields: fields,
          profileName: profileName,
          labels: labels,
        );
        await t.insert('scans', _scanRow(s));
        await t.update('pcs', {'next_seq': seq + 1}, where: 'id = ?', whereArgs: [pcId]);
        return s;
      });

  /// `kv` key of the current batch number of a PC.
  static String batchKey(String pcId) => 'batch:$pcId';

  /// `kv` key of the values of the batch fields of a PC.
  static String batchValuesKey(String pcId) => 'batch_values:$pcId';

  /// `kv` key of the values last given to each field of a PC, offered as suggestions.
  static String lastValuesKey(String pcId) => 'last_values:$pcId';

  /// Codes scanned in [batch] of this PC, for the `never-in-batch` duplicate guard. Scans the
  /// user discarded do not count: they were never typed.
  Future<Set<String>> codesInBatch(String pcId, int batch) async {
    final rows = await _db.query(
      'scans',
      columns: ['code'],
      where: "pc_id = ? AND batch = ? AND state != 'discarded'",
      whereArgs: [pcId, batch],
    );
    return {for (final r in rows) r['code']! as String};
  }

  Future<int> nextSeq(String pcId) async {
    final rows = await _db.query('pcs', columns: ['next_seq'], where: 'id = ?', whereArgs: [pcId]);
    return rows.isEmpty ? 1 : rows.first['next_seq']! as int;
  }

  Future<void> updateScan(ScanRecord s) => _db.update(
        'scans',
        _stateRow(s),
        where: 'pc_id = ? AND seq = ?',
        whereArgs: [s.pcId, s.seq],
      );

  /// [updateScan] for many scans, in one transaction and one trip to the database.
  Future<void> updateScans(List<ScanRecord> scans) => _db.transaction((t) async {
        final batch = t.batch();
        for (final s in scans) {
          batch.update('scans', _stateRow(s),
              where: 'pc_id = ? AND seq = ?', whereArgs: [s.pcId, s.seq]);
        }
        await batch.commit(noResult: true);
      });

  Map<String, Object?> _stateRow(ScanRecord s) => {
        'state': s.state.name,
        'reason': s.reason,
        'updated_at': s.updatedAt.millisecondsSinceEpoch,
      };

  Future<ScanRecord?> scan(String pcId, int seq) async {
    final rows =
        await _db.query('scans', where: 'pc_id = ? AND seq = ?', whereArgs: [pcId, seq]);
    return rows.isEmpty ? null : _scanFrom(rows.first);
  }

  Future<List<ScanRecord>> recent(String pcId, {int limit = 50}) async {
    final rows = await _db.query(
      'scans',
      where: 'pc_id = ?',
      whereArgs: [pcId],
      orderBy: 'seq DESC',
      limit: limit,
    );
    return rows.map(_scanFrom).toList();
  }

  /// Scans without a final state: unsent, sent and queued, oldest first.
  Future<List<ScanRecord>> openScans(String pcId) async {
    final rows = await _db.query(
      'scans',
      where: "pc_id = ? AND state IN ('unsent', 'sent', 'queued')",
      whereArgs: [pcId],
      orderBy: 'seq',
    );
    return rows.map(_scanFrom).toList();
  }

  /// Uncertain scans the user has not dealt with: not resent and not marked as typed. Oldest
  /// first. They stay `uncertain` (final) in storage; resending creates a new scan that
  /// points back to them with `resent_of`.
  Future<List<ScanRecord>> openUncertain(String pcId) async {
    final rows = await _db.rawQuery(
      "SELECT * FROM scans s WHERE s.pc_id = ? AND s.state = 'uncertain' "
      'AND NOT EXISTS (SELECT 1 FROM scans n WHERE n.pc_id = s.pc_id AND n.resent_of = s.seq) '
      'ORDER BY s.seq',
      [pcId],
    );
    return rows.map(_scanFrom).toList();
  }

  Map<String, Object?> _scanRow(ScanRecord s) => {
        'pc_id': s.pcId,
        'seq': s.seq,
        'code': s.code,
        'format': s.format,
        'captured_at': s.capturedAt.millisecondsSinceEpoch,
        'state': s.state.name,
        'reason': s.reason,
        'updated_at': s.updatedAt.millisecondsSinceEpoch,
        'profile': s.profile,
        'batch': s.batch,
        'resent_of': s.resentOf,
        'fields': jsonEncode(s.fields),
        'profile_name': s.profileName,
        'labels': jsonEncode(s.labels),
      };

  ScanRecord _scanFrom(Map<String, Object?> r) => ScanRecord(
        pcId: r['pc_id']! as String,
        seq: r['seq']! as int,
        code: r['code']! as String,
        format: r['format']! as String,
        capturedAt: DateTime.fromMillisecondsSinceEpoch(r['captured_at']! as int),
        state: ScanState.parse(r['state']! as String),
        reason: r['reason'] as String?,
        updatedAt: DateTime.fromMillisecondsSinceEpoch(r['updated_at']! as int),
        profile: r['profile']! as String,
        batch: r['batch']! as int,
        resentOf: r['resent_of'] as int?,
        fields: (jsonDecode(r['fields']! as String) as Map<String, dynamic>).cast<String, String>(),
        profileName: r['profile_name']! as String,
        labels: (jsonDecode(r['labels']! as String) as Map<String, dynamic>).cast<String, String>(),
      );

  // History ------------------------------------------------------------------------------

  /// Rows written since the database was opened: while the number stays, nothing in it
  /// has changed.
  Future<int> writeCount() async =>
      (await _db.rawQuery('SELECT total_changes() AS n')).first['n']! as int;

  /// Every scan of every PC, newest first.
  Future<List<ScanRecord>> history() async {
    final rows = await _db.query('scans', orderBy: 'captured_at DESC, seq DESC');
    return rows.map(_scanFrom).toList();
  }

  /// The current batch of each PC.
  Future<Map<String, int>> currentBatches() async {
    final settings = await readSettings();
    return {
      for (final pc in await _db.query('pcs', columns: ['id']))
        pc['id']! as String: int.tryParse(settings[batchKey(pc['id']! as String)] ?? '') ?? 1,
    };
  }

  /// Deletes from the history of [pcId] the scans [wanted] picks, as far as it is safe (see
  /// [deletableSeqs]). It never touches `next_seq`.
  Future<Deletion> deleteScans(String pcId, bool Function(HistoryRef) wanted) =>
      _db.transaction((t) async {
        final rows = await t.query('scans',
            columns: ['seq', 'state', 'resent_of', 'batch', 'captured_at'],
            where: 'pc_id = ?',
            whereArgs: [pcId]);
        final all = [
          for (final r in rows)
            HistoryRef(
              seq: r['seq']! as int,
              state: ScanState.parse(r['state']! as String),
              resentOf: r['resent_of'] as int?,
              batch: r['batch']! as int,
              capturedAt: DateTime.fromMillisecondsSinceEpoch(r['captured_at']! as int),
            ),
        ];
        final doomed = deletableSeqs(all, wanted);
        final batch = t.batch();
        for (final seq in doomed) {
          batch.delete('scans', where: 'pc_id = ? AND seq = ?', whereArgs: [pcId, seq]);
        }
        await batch.commit(noResult: true);
        return Deletion(deleted: doomed.length, kept: all.where(wanted).length - doomed.length);
      });
}
