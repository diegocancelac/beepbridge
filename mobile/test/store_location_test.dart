// Where the database is opened (SPEC §6.5): iOS must keep it out of backups.

import 'dart:io';

import 'package:beepbridge/src/store.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

const storage = MethodChannel('cc.diegocancela.beepbridge/storage');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  sqfliteFfiInit();

  // The folder sqflite would use, and the one the iOS side hands out.
  late Directory usual;
  late Directory excluded;
  var asked = 0;

  setUp(() async {
    usual = await Directory.systemTemp.createTemp('bb-usual');
    excluded = await Directory.systemTemp.createTemp('bb-excluded');
    await databaseFactoryFfi.setDatabasesPath(usual.path);
    asked = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(storage, (call) async {
      expect(call.method, 'databaseDirectory');
      asked++;
      return excluded.path;
    });
  });

  tearDown(() async {
    debugDefaultTargetPlatformOverride = null;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(storage, null);
    await usual.delete(recursive: true);
    await excluded.delete(recursive: true);
  });

  bool holdsDatabase(Directory d) => File(p.join(d.path, 'beepbridge.db')).existsSync();

  test('iOS opens it in the folder that is left out of backups', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    final store = await Store.open(factory: databaseFactoryFfi);
    await store.writeSetting('k', 'v');
    // SQLite puts its auxiliary files next to the database.
    expect(excluded.listSync().map((f) => p.basename(f.path)),
        containsAll(['beepbridge.db', 'beepbridge.db-wal']));
    expect(usual.listSync(), isEmpty);
    await store.close();
  });

  test('Android keeps the path it had: an update must find its data', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    final store = await Store.open(factory: databaseFactoryFfi);
    expect(holdsDatabase(usual), isTrue);
    expect(holdsDatabase(excluded), isFalse);
    expect(asked, 0);
    await store.close();
  });

  test('iOS does not fall back to a folder that is backed up', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(
        storage, (_) async => throw PlatformException(code: 'storage'));
    await expectLater(
        Store.open(factory: databaseFactoryFfi), throwsA(isA<PlatformException>()));
    expect(usual.listSync(), isEmpty);
  });
}
