import 'dart:typed_data';

import 'package:beepbridge/src/app_state.dart';
import 'package:beepbridge/src/connection.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

PcRecord freshPairing() => PcRecord(
  id: 'ab' * 16,
  name: 'Office-PC',
  publicKey: Uint8List(32),
  fingerprint: 'ABAB ABAB ABAB ABAB',
  addresses: ['192.168.1.20'],
  port: 47120,
  pairedAt: DateTime(2026),
);

/// A connection that never touches the network.
class QuietConnection extends Connection {
  QuietConnection(ScanBook book, Store store)
    : super(
        book: book,
        store: store,
        secret: Uint8List(32),
        device: ffi.DeviceInfo(name: 'Test', platform: 'test', app: '0'),
      );

  int starts = 0;
  bool disposed = false;

  @override
  void start() => starts++;

  @override
  void dispose() {
    disposed = true;
    super.dispose();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  sqfliteFfiInit();
  late Store store;

  setUp(() async {
    store = await Store.open(
      factory: databaseFactoryFfi,
      path: inMemoryDatabasePath,
    );
    await store.savePc(freshPairing());
  });

  tearDown(() => store.close());

  Future<ScanRecord> captureAs(String code, ScanState state) async {
    final s = await store.capture(
      freshPairing().id,
      code,
      'qr',
      DateTime(2026),
    );
    s.state = state;
    await store.updateScan(s);
    return s;
  }

  group('pairing a PC that is already paired', () {
    test(
      'keeps next_seq, so the next capture does not collide with an old scan',
      () async {
        await captureAs('A', ScanState.typed);
        await captureAs('B', ScanState.typed);
        expect(await store.nextSeq(freshPairing().id), 3);

        await store.savePc(freshPairing());

        expect(await store.nextSeq(freshPairing().id), 3);
        final s = await store.capture(
          freshPairing().id,
          'C',
          'qr',
          DateTime(2026),
        );
        expect(s.seq, 3);
      },
    );

    test(
      'turns sent-unconfirmed scans into uncertain and leaves the rest alone',
      () async {
        await captureAs('UNSENT', ScanState.unsent);
        await captureAs('SENT', ScanState.sent);
        await captureAs('QUEUED', ScanState.queued);
        await captureAs('TYPED', ScanState.typed);

        await store.savePc(freshPairing());

        final id = freshPairing().id;
        expect((await store.scan(id, 1))!.state, ScanState.unsent);
        expect((await store.scan(id, 2))!.state, ScanState.uncertain);
        expect((await store.scan(id, 3))!.state, ScanState.uncertain);
        expect((await store.scan(id, 4))!.state, ScanState.typed);
        expect((await store.scan(id, 2))!.reason, 'purged');
      },
    );

    test('a first pairing stores the PC as given', () async {
      final other = PcRecord(
        id: 'cd' * 16,
        name: 'Other',
        publicKey: Uint8List(32),
        fingerprint: 'CDCD CDCD CDCD CDCD',
        addresses: ['192.168.1.21'],
        port: 47120,
        pairedAt: DateTime(2026),
      );
      await store.savePc(other);
      expect(await store.nextSeq(other.id), 1);
    });
  });

  test(
    'pairing the active PC again reloads its connection and its scans',
    () async {
      final settings = Settings(store);
      final made = <QuietConnection>[];
      final app = AppState(
        store,
        settings,
        ffi.Identity(secret: Uint8List(32), publicKey: Uint8List(32), id: 'me'),
        connectionFactory: (book) {
          final c = QuietConnection(book, store);
          made.add(c);
          return c;
        },
      );
      addTearDown(app.dispose);

      app.pcs = await store.pcs();
      await app.activate(freshPairing().id);
      await captureAs('SENT', ScanState.sent);
      final oldBook = app.book!;
      expect(made.length, 1);

      await app.addPc(freshPairing());

      expect(made.length, 2, reason: 'a new connection was built');
      expect(made.first.disposed, isTrue, reason: 'the old one was shut down');
      expect(made.last.starts, 1, reason: 'and the new one started');
      expect(identical(app.book, oldBook), isFalse);
      expect(
        app.book!.open,
        isEmpty,
        reason: 'the book was reloaded: nothing is open any more',
      );
      expect(app.book!.recent.single.state, ScanState.uncertain);
    },
  );
}
