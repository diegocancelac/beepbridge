// End to end: this app's Dart code (sockets, pairing, Connection, ScanBook) and the real
// Rust core through FFI, against a real desktop core with a recording injector.
//
// Needs two binaries built for the host; skipped otherwise:
//   cargo build -p bb_ffi -p bb-desktop --example headless_pc
//   BB_FFI_LIB=../target/debug/libbb_ffi.so \
//   BB_HEADLESS_PC=../target/debug/examples/headless_pc flutter test test/e2e_test.dart

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:beepbridge/src/connection.dart';
import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/pairing.dart';
import 'package:beepbridge/src/rust/api.dart' as ffi;
import 'package:beepbridge/src/rust/frb_generated.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

final _lib = Platform.environment['BB_FFI_LIB'];
final _pcBin = Platform.environment['BB_HEADLESS_PC'];

class HeadlessPc {
  HeadlessPc._(this._p, this._lines);

  final Process _p;
  final StreamQueue _lines;
  late int port;

  static Future<HeadlessPc> start(String dir) async {
    final p = await Process.start(_pcBin!, [dir]);
    final lines = StreamQueue(p.stdout.transform(utf8.decoder).transform(const LineSplitter()));
    final pc = HeadlessPc._(p, lines);
    final ready = await lines.next(timeout: const Duration(seconds: 20));
    pc.port = int.parse(ready.split(' ')[1]);
    return pc;
  }

  Future<String> ask(String cmd) async {
    _p.stdin.writeln(cmd);
    await _p.stdin.flush();
    final line = await _lines.next(timeout: const Duration(seconds: 5));
    return line.substring(line.indexOf(' ') + 1);
  }

  void tell(String cmd) => _p.stdin.writeln(cmd);

  Future<String> typed() async => jsonDecode(await ask('typed')) as String;

  Future<void> stop() async {
    tell('quit');
    await _p.exitCode.timeout(const Duration(seconds: 5), onTimeout: () {
      _p.kill();
      return -1;
    });
  }
}

/// Minimal line queue (avoids a dependency on package:async).
class StreamQueue {
  StreamQueue(Stream<String> s) {
    s.listen((l) {
      if (_waiting.isNotEmpty) {
        _waiting.removeAt(0).complete(l);
      } else {
        _buffer.add(l);
      }
    });
  }

  final _buffer = <String>[];
  final _waiting = <Completer<String>>[];

  Future<String> next({required Duration timeout}) {
    if (_buffer.isNotEmpty) return Future.value(_buffer.removeAt(0));
    final c = Completer<String>();
    _waiting.add(c);
    return c.future.timeout(timeout);
  }
}

Future<void> until(bool Function() ok, {Duration timeout = const Duration(seconds: 10)}) async {
  final end = DateTime.now().add(timeout);
  while (!ok()) {
    if (DateTime.now().isAfter(end)) throw TimeoutException('condition not met');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  final skip = (_lib == null || _pcBin == null) ? 'set BB_FFI_LIB and BB_HEADLESS_PC' : null;
  late Directory dir;
  late HeadlessPc pc;
  const device = ffi.DeviceInfo(name: 'Test phone', platform: 'test', app: '0.1.0');

  setUpAll(() async {
    if (skip != null) return;
    sqfliteFfiInit();
    await RustLib.init(externalLibrary: ExternalLibrary.open(_lib!));
  });

  setUp(() async {
    if (skip != null) return;
    dir = await Directory.systemTemp.createTemp('bb-e2e');
    pc = await HeadlessPc.start(dir.path);
  });

  tearDown(() async {
    if (skip != null) return;
    await pc.stop();
    await dir.delete(recursive: true);
  });

  test('pair, scan, typed once; refusals come back as unsent', () async {
    final me = ffi.generateIdentity();
    final code = await pc.ask('pair');
    final paired = await pairWithPc(
      addresses: ['127.0.0.1'],
      port: pc.port,
      code: code,
      secret: me.secret,
      device: device,
    );
    expect(paired.fingerprint, hasLength(19));

    final store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(paired);
    final book = ScanBook(store, paired);
    await book.load();
    final conn = Connection(book: book, store: store, secret: me.secret, device: device)..start();
    await until(() => conn.status == LinkStatus.online);

    final s = await book.capture('8412345678905', 'ean13');
    expect(s.state, ScanState.sent);
    await until(() => book.recent.first.state == ScanState.typed);
    expect(await pc.typed(), '8412345678905<Enter>');

    // A locked screen hands the scan back: unsent, with the reason, and discardable.
    pc.tell('lock');
    final locked = await book.capture('LOCKED', 'qr');
    await until(() => book.recent.any((r) => r.seq == locked.seq && r.state == ScanState.unsent));
    expect(book.recent.firstWhere((r) => r.seq == locked.seq).reason, 'screen_locked');
    expect(await book.discard(locked.seq), isTrue);
    pc.tell('unlock');

    // Reconnect with nothing unconfirmed: still typed exactly once.
    conn.stop();
    conn.start();
    await until(() => conn.status == LinkStatus.online);
    expect(await pc.typed(), '8412345678905<Enter>');

    conn.dispose();
    book.dispose();
    await store.close();
  }, skip: skip);

  test('the profile chosen on the phone is the one the PC types with, live edits included', () async {
    final me = ffi.generateIdentity();
    final code = await pc.ask('pair');
    final paired = await pairWithPc(
      addresses: ['127.0.0.1'],
      port: pc.port,
      code: code,
      secret: me.secret,
      device: device,
    );
    final store = await Store.open(
      factory: databaseFactoryFfi,
      path: inMemoryDatabasePath,
    );
    await store.savePc(paired);
    final book = ScanBook(store, paired);
    await book.load();
    final conn = Connection(
      book: book,
      store: store,
      secret: me.secret,
      device: device,
    )..start();
    await until(() => conn.status == LinkStatus.online);

    // The PC defines a profile while the phone is connected; the phone gets it without reconnecting.
    String inv(String prefix) => jsonEncode({
      'id': 'inv',
      'name': 'Inventory',
      'before': [
        {'text': prefix},
        {'key': 'Tab'},
      ],
      'after': [
        {'key': 'Enter'},
      ],
      'fields': [],
      'code': {
        'control': 'strip',
        'charset': 'unicode',
        'max_len': 512,
        'trim': true,
      },
      'char_delay_ms': 0,
      'scan_delay_ms': 0,
    });
    expect(await pc.ask('profile ${inv('LOT-')}'), 'inv');
    await until(() => paired.profiles.any((p) => p.id == 'inv'));
    expect(await book.selectProfile('inv'), isTrue);

    final s = await book.capture('12345', 'qr');
    expect(s.profile, 'inv');
    await until(() => book.recent.first.state == ScanState.typed);
    expect(await pc.typed(), 'LOT-<Tab>12345<Enter>');

    // An edit on the PC changes the next scan.
    expect(await pc.ask('profile ${inv('SKU-')}'), 'inv');
    await until(() => paired.profilesJson!.contains('SKU-'));
    await book.capture('67890', 'qr');
    await until(
      () =>
          book.recent.first.state == ScanState.typed &&
          book.recent.first.seq == s.seq + 1,
    );
    expect(await pc.typed(), 'LOT-<Tab>12345<Enter>SKU-<Tab>67890<Enter>');

    // Deleting it on the PC: new scans go back to Default and the user is told.
    final gone = <String>[];
    final sub = book.profileGone.listen(gone.add);
    expect(await pc.ask('delete-profile inv'), 'DELETED');
    await until(() => gone.isNotEmpty);
    await sub.cancel();
    expect(gone, ['Inventory']);
    expect(book.profile.id, 'default');
    await book.capture('ABC', 'qr');
    await until(
      () =>
          book.recent.first.state == ScanState.typed &&
          book.recent.first.seq == s.seq + 2,
    );
    expect(await pc.typed(), endsWith('ABC<Enter>'));

    conn.dispose();
    book.dispose();
    await store.close();
  }, skip: skip);

  group('backlog release', () {
    late Store store;
    late ScanBook book;
    late Connection conn;
    late ffi.Identity me;

    Future<void> pairedBacklog(List<String> codes) async {
      me = ffi.generateIdentity();
      final paired = await pairWithPc(
        addresses: ['127.0.0.1'],
        port: pc.port,
        code: await pc.ask('pair'),
        secret: me.secret,
        device: device,
      );
      store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
      await store.savePc(paired);
      // No grace window: whatever was captured while offline is backlog.
      book = ScanBook(store, paired, graceWindow: () => Duration.zero);
      await book.load();
      for (final c in codes) {
        await book.capture(c, 'qr');
      }
      conn = Connection(book: book, store: store, secret: me.secret, device: device)..start();
      await until(() => conn.status == LinkStatus.online);
      expect(await pc.typed(), '', reason: 'nothing is typed by reconnecting');
      expect(book.backlog, hasLength(codes.length));
    }

    tearDown(() async {
      conn.dispose();
      book.dispose();
      await store.close();
    });

    test('Send: countdown on both sides, then typed in order as one block', () async {
      await pc.ask('countdown 3');
      await pairedBacklog(['A', 'B', 'C']);
      final run = (await book.release())!;
      await until(() => book.countingDown.isNotEmpty);
      expect(book.countingDown.single.id, run.id);
      expect(book.countingDown.single.target, isNotEmpty, reason: 'the PC names the window');
      expect(await pc.typed(), '', reason: 'still counting down');
      await until(() => book.open.isEmpty, timeout: const Duration(seconds: 15));
      expect(await pc.typed(), 'A<Enter>B<Enter>C<Enter>');
      expect(book.recent.every((s) => s.state == ScanState.typed), isTrue);
      expect(book.countingDown, isEmpty);
    });

    test('Cancel from the phone: nothing is typed and the scans are backlog again', () async {
      await pc.ask('countdown 5');
      await pairedBacklog(['A', 'B']);
      final run = (await book.release())!;
      await until(() => book.countingDown.isNotEmpty);
      expect(book.canCancelRelease, isTrue);
      expect(book.cancelRelease(run), isTrue);
      // The backlog is reloaded a moment before the release is closed: wait for both.
      await until(() => book.backlog.length == 2 && book.countingDown.isEmpty);
      expect(book.backlog.every((s) => s.reason == 'release_cancelled'), isTrue);
      expect(book.countingDown, isEmpty);
      await Future<void>.delayed(const Duration(milliseconds: 500));
      expect(await pc.typed(), '');

      // The same scans, same seq, can be sent again and are typed this time.
      final seqs = book.backlog.map((s) => s.seq).toList();
      await pc.ask('countdown 3');
      await book.release();
      await until(() => book.open.isEmpty, timeout: const Duration(seconds: 15));
      expect(await pc.typed(), 'A<Enter>B<Enter>');
      expect(book.recent.map((s) => s.seq).toSet(), seqs.toSet());
    });

    test('Cancel from the PC hands the scans back to the phone', () async {
      await pc.ask('countdown 5');
      await pairedBacklog(['A']);
      await book.release();
      await until(() => book.countingDown.isNotEmpty);
      expect(await pc.ask('cancel-releases'), 'CANCELLED');
      await until(() => book.backlog.length == 1);
      expect(book.backlog.single.reason, 'release_cancelled');
      expect(await pc.typed(), '');
    });

    test('a scan captured during the countdown joins it and keeps the order', () async {
      await pc.ask('countdown 4');
      await pairedBacklog(['A']);
      await book.release();
      await until(() => book.countingDown.isNotEmpty);
      final b = await book.capture('B', 'qr');
      expect(b.state, ScanState.sent);
      await until(() => book.open.isEmpty, timeout: const Duration(seconds: 15));
      expect(await pc.typed(), 'A<Enter>B<Enter>');
    });
  }, skip: skip);

  group('fields', () {
    late Store store;
    late ScanBook book;
    late Connection conn;
    late ffi.Identity me;

    Map<String, Object?> field(String id, String type, String mode, {bool required = false}) => {
          'id': id,
          'label': id,
          'type': type,
          'mode': mode,
          'required': required,
          if (type == 'choice') 'options': ['S', 'M'],
        };

    /// `LOT-lot Tab code Tab qty size Tab note Enter`, with line breaks in the *code* mapped to
    /// Enter: the mapping must never apply to a field.
    String inventory({bool extraRequired = false}) => jsonEncode({
          'id': 'inv',
          'name': 'Inventory',
          'before': [
            {'text': 'LOT-'},
            {'field': 'lot'},
            {'key': 'Tab'},
          ],
          'after': [
            {'key': 'Tab'},
            {'field': 'qty'},
            {'field': 'size'},
            {'key': 'Tab'},
            {'field': 'note'},
            {'key': 'Enter'},
          ],
          'fields': [
            field('lot', 'text', 'batch', required: true),
            field('qty', 'number', 'each', required: true),
            field('size', 'choice', 'each'),
            field('note', 'text', 'each'),
            if (extraRequired) field('owner', 'text', 'each', required: true),
          ],
          'code': {
            'control': 'map',
            'map': {
              'U+000A': {'key': 'Enter'},
              'U+000D': {'key': 'Enter'},
            },
            'charset': 'unicode',
            'max_len': 512,
            'trim': true,
          },
        });

    Future<void> open() async {
      store = await Store.open(factory: databaseFactoryFfi, path: '${dir.path}/phone.db');
      // No grace window: whatever is left from before is backlog.
      book = ScanBook(store, (await store.pcs()).single, graceWindow: () => Duration.zero);
      await book.load();
    }

    Future<void> connect() async {
      conn = Connection(book: book, store: store, secret: me.secret, device: device)..start();
      await until(() => conn.status == LinkStatus.online);
    }

    /// Paired, connected and with the `inv` profile picked.
    Future<void> paired() async {
      me = ffi.generateIdentity();
      final record = await pairWithPc(
        addresses: ['127.0.0.1'],
        port: pc.port,
        code: await pc.ask('pair'),
        secret: me.secret,
        device: device,
      );
      store = await Store.open(factory: databaseFactoryFfi, path: '${dir.path}/phone.db');
      await store.savePc(record);
      await store.close();
      await open();
      await connect();
      expect(await pc.ask('profile ${inventory()}'), 'inv');
      await until(() => book.pc.profiles.any((p) => p.id == 'inv' && p.selectable));
      expect(await book.selectProfile('inv'), isTrue);
    }

    /// The app and its connection are closed; [open] brings the app back.
    Future<void> close() async {
      conn.dispose();
      book.dispose();
      await store.close();
    }

    ScanRecord recent(int seq) => book.recent.firstWhere((r) => r.seq == seq);

    test('values are typed in place, and a line break in one is never an Enter', () async {
      await paired();
      await book.setBatchValues(book.profile, {'lot': 'A7'});
      final s = await book.capture('CODE', 'qr',
          each: {'qty': '3', 'size': 'M', 'note': 'one\ntwo\r\nthree\u2028four'});
      await until(() => recent(s.seq).state == ScanState.typed);
      expect(await pc.typed(), 'LOT-A7<Tab>CODE<Tab>3M<Tab>onetwothreefour<Enter>');
      await close();
    });

    test('queued offline, kept across a restart and typed with the values of then', () async {
      await paired();
      await book.setBatchValues(book.profile, {'lot': 'A7'});
      conn.dispose();
      final a = await book.capture('ONE', 'qr', each: {'qty': '1', 'size': '', 'note': ''});
      await book.setBatchValues(book.profile, {'lot': 'B9'});
      await book.capture('TWO', 'qr', each: {'qty': '2', 'size': 'S', 'note': 'x'});
      expect(a.state, ScanState.unsent);
      book.dispose();
      await store.close();

      await open();
      expect(book.backlog.map((s) => s.fields['lot']), ['A7', 'B9']);
      await pc.ask('countdown 3');
      await connect();
      expect(await pc.typed(), '');
      await book.release();
      await until(() => book.open.isEmpty, timeout: const Duration(seconds: 15));
      expect(await pc.typed(),
          'LOT-A7<Tab>ONE<Tab>1<Tab><Enter>LOT-B9<Tab>TWO<Tab>2S<Tab>x<Enter>');
      await close();
    });

    test('a field made required on the PC rejects the queued scan and types nothing', () async {
      await paired();
      await book.setBatchValues(book.profile, {'lot': 'A7'});
      conn.dispose();
      final s = await book.capture('OLD', 'qr', each: {'qty': '1', 'size': '', 'note': ''});
      expect(await pc.ask('profile ${inventory(extraRequired: true)}'), 'inv');
      await pc.ask('countdown 3');
      await connect();
      await book.release();
      await until(() => recent(s.seq).state == ScanState.rejected,
          timeout: const Duration(seconds: 15));
      expect(recent(s.seq).reason, 'missing_field');
      expect(await pc.typed(), '');
      await close();
    });
  }, skip: skip);

  test('a wrong code never pairs', () async {
    final me = ffi.generateIdentity();
    final code = await pc.ask('pair');
    final wrong = code == '000000' ? '111111' : '000000';
    await expectLater(
      pairWithPc(addresses: ['127.0.0.1'], port: pc.port, code: wrong, secret: me.secret, device: device),
      throwsA(isA<PairException>().having((e) => e.failure, 'failure', PairFailure.refused)),
    );
  }, skip: skip);

  test('a phone the PC does not know is refused as not paired', () async {
    final stranger = ffi.generateIdentity();
    final other = ffi.generateIdentity();
    // Pair one identity, then connect with another key pinned to the same PC.
    final code = await pc.ask('pair');
    final paired = await pairWithPc(
        addresses: ['127.0.0.1'], port: pc.port, code: code, secret: other.secret, device: device);
    final store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(paired);
    final book = ScanBook(store, paired);
    await book.load();
    final conn = Connection(book: book, store: store, secret: stranger.secret, device: device)..start();
    await until(() => conn.status == LinkStatus.unpaired);
    expect(conn.lastError, 'not_paired');
    conn.dispose();
    book.dispose();
    await store.close();
  }, skip: skip);
}
