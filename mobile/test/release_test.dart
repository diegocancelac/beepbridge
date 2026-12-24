// Grace window, backlog, release, countdown, cancel and the pending screen's actions
// (SPEC §6.6, §9.2). Driven through ScanBook with a fake clock and a recording writer.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/scan_book.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

PcRecord pc() => PcRecord(
      id: 'ab' * 16,
      name: 'Office-PC',
      publicKey: Uint8List(32),
      fingerprint: 'ABAB ABAB ABAB ABAB',
      addresses: ['192.168.1.20'],
      port: 47120,
      pairedAt: DateTime(2026),
    );

class Wire {
  final sent = <(int, String?)>[];
  final cancelled = <String>[];

  bool write(ScanRecord s, {String? release}) {
    sent.add((s.seq, release));
    return true;
  }

  bool cancel(String release) {
    cancelled.add(release);
    return true;
  }

  List<int> get seqs => [for (final (s, _) in sent) s];
}

void main() {
  sqfliteFfiInit();
  late Store store;
  late ScanBook book;
  late Wire wire;
  late List<FeedbackEvent> events;
  late StreamSubscription<FeedbackEvent> sub;
  late DateTime now;
  var grace = const Duration(seconds: 10);
  var ids = 0;

  /// A fixed pause, for checks that something does not happen.
  Future<void> settle() => Future<void>.delayed(const Duration(milliseconds: 20));

  /// Waits for something that does happen, however loaded the machine is.
  Future<void> until(bool Function() done) async {
    final watch = Stopwatch()..start();
    while (!done()) {
      if (watch.elapsed > const Duration(seconds: 20)) fail('it never happened');
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  }

  setUp(() async {
    now = DateTime(2026, 12, 17, 10);
    grace = const Duration(seconds: 10);
    ids = 0;
    store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(pc());
    book = ScanBook(
      store,
      pc(),
      clock: () => now,
      receivedTimeout: const Duration(seconds: 30),
      graceWindow: () => grace,
      releaseId: () => 'rel-${++ids}',
    );
    await book.load();
    wire = Wire();
    events = [];
    sub = book.feedback.listen(events.add);
  });

  tearDown(() async {
    await sub.cancel();
    book.dispose();
    await store.close();
  });

  Future<void> online({String typing = 'armed', bool canCancel = true}) async {
    book.linkState(typing, null, 0, const []);
    book.linkReady(wire.write, canceller: canCancel ? wire.cancel : null);
    await settle();
  }

  Future<void> offlineScans(List<String> codes, {Duration apart = Duration.zero}) async {
    for (final c in codes) {
      await book.capture(c, 'qr');
      now = now.add(apart);
    }
  }

  ScanRecord? row(int seq) => book.open.where((s) => s.seq == seq).firstOrNull;

  group('grace window', () {
    test('a short drop: everything held is sent again by itself, in order, once', () async {
      await offlineScans(['A', 'B', 'C'], apart: const Duration(seconds: 1));
      now = now.add(const Duration(seconds: 3));
      // The pass ends by reading the lists again.
      var passed = false;
      book.addListener(() => passed = wire.sent.length == 3);
      await online();
      await until(() => passed);
      expect(wire.seqs, [1, 2, 3]);
      expect(wire.sent.every((e) => e.$2 == null), isTrue, reason: 'live, not a release');
      expect(book.backlog, isEmpty);
      expect(book.inFlight.map((s) => s.seq), [1, 2, 3]);
      // A second evaluation (state message) must not send them twice.
      book.linkState('armed', null, 0, const []);
      await settle();
      expect(wire.seqs, [1, 2, 3]);
    });

    test('a long drop: nothing is sent, all of it is backlog', () async {
      await offlineScans(['A', 'B']);
      now = now.add(const Duration(seconds: 30));
      await online();
      expect(wire.sent, isEmpty);
      expect(book.backlog.map((s) => s.seq), [1, 2]);
    });

    test('one old scan makes the whole set backlog', () async {
      await book.capture('OLD', 'qr');
      now = now.add(const Duration(seconds: 25));
      await book.capture('NEW', 'qr');
      now = now.add(const Duration(seconds: 2));
      await online();
      expect(wire.sent, isEmpty);
      expect(book.backlog, hasLength(2));
    });

    test('a grace window of 0 turns the automatic resend off', () async {
      grace = Duration.zero;
      await book.capture('A', 'qr');
      await online();
      expect(wire.sent, isEmpty);
      expect(book.backlog, hasLength(1));
    });

    test('new scans join the end of the backlog, so the order never changes', () async {
      await offlineScans(['A', 'B']);
      now = now.add(const Duration(minutes: 5));
      await online();
      final c = await book.capture('C', 'qr');
      expect(c.state, ScanState.unsent);
      expect(c.reason, 'backlog');
      expect(wire.sent, isEmpty, reason: 'nothing typed while a backlog exists');
      expect(book.backlog.map((s) => s.seq), [1, 2, 3]);
    });

    test('a paused PC that is armed again within the grace window gets the scans back', () async {
      await online(typing: 'paused');
      await book.capture('A', 'qr');
      now = now.add(const Duration(seconds: 4));
      expect(wire.sent, isEmpty);
      book.linkState('armed', null, 0, const []);
      await settle();
      expect(wire.seqs, [1]);
    });

    test('a scan the user cancelled is never sent again by the grace window', () async {
      await online();
      final s = await book.capture('A', 'qr');
      await book.applyStatuses([(s.seq, 'deferred', 'release_cancelled')]);
      expect(row(s.seq)!.state, ScanState.unsent);
      wire.sent.clear();
      book.linkLost();
      await online();
      expect(wire.sent, isEmpty, reason: 'young, but it was cancelled on purpose');
      expect(book.backlog.single.reason, 'release_cancelled');
    });
  });

  group('release', () {
    Future<void> backlogOf(List<String> codes) async {
      await offlineScans(codes);
      now = now.add(const Duration(minutes: 1));
      await online();
    }

    test('Send all: one release id, every scan, oldest first', () async {
      await backlogOf(['A', 'B', 'C']);
      final run = await book.release();
      expect(run!.id, 'rel-1');
      expect(run.count, 3);
      expect(wire.sent, [(1, 'rel-1'), (2, 'rel-1'), (3, 'rel-1')]);
      expect(book.backlog, isEmpty);
      expect(book.inFlight, hasLength(3), reason: 'sent, unconfirmed: cannot be discarded');
      expect(await book.discard(1), isFalse);
    });

    test('Send selected: only those; the rest stay backlog and new scans wait behind them', () async {
      await backlogOf(['A', 'B', 'C']);
      await book.release(seqs: [2]);
      expect(wire.sent, [(2, 'rel-1')]);
      expect(book.backlog.map((s) => s.seq), [1, 3]);
      final d = await book.capture('D', 'qr');
      expect(d.reason, 'backlog');
      expect(wire.seqs, [2]);
    });

    test('a release is refused while offline or while the PC is paused', () async {
      await offlineScans(['A']);
      expect(book.sendBlockedReason, 'offline');
      expect(await book.release(), isNull);
      now = now.add(const Duration(minutes: 1));
      await online(typing: 'paused');
      expect(book.sendBlockedReason, 'paused');
      expect(await book.release(), isNull);
      expect(wire.sent, isEmpty);
      expect(book.backlog, hasLength(1));
    });

    test('at most 200 scans per release; the rest stay backlog', () async {
      await backlogOf([for (var i = 0; i < 205; i++) 'C$i']);
      final run = await book.release();
      expect(run!.count, maxRelease);
      expect(wire.sent, hasLength(200));
      expect(wire.seqs.first, 1);
      expect(wire.seqs.last, 200);
      expect(book.backlog.map((s) => s.seq), [201, 202, 203, 204, 205]);
    });

    test('discard all: every unsent scan and nothing else, read again only once', () async {
      await online();
      await book.capture('SENT', 'qr');
      book.linkLost();
      await offlineScans(['A', 'B', 'C']);
      final why = book.backlog.first.reason;
      var reloads = 0;
      book.addListener(() => reloads++);

      expect(await book.discardAllUnsent(), 3);
      expect(reloads, 1);
      expect(book.open.map((s) => (s.seq, s.state)), [(1, ScanState.sent)]);
      for (final seq in [2, 3, 4]) {
        final s = (await store.scan(pc().id, seq))!;
        expect((s.state, s.reason), (ScanState.discarded, why));
      }
    });

    test('the release id is random hex when none is injected', () {
      final a = newReleaseId();
      final b = newReleaseId();
      expect(a, matches(RegExp(r'^[0-9a-f]{32}$')));
      expect(a, isNot(b));
    });
  });

  group('countdown', () {
    Future<ReleaseRun> started(List<String> codes) async {
      await offlineScans(codes);
      now = now.add(const Duration(minutes: 1));
      await online();
      return (await book.release())!;
    }

    test('the PC announces the countdown and its target; the phone keeps both', () async {
      final run = await started(['A', 'B']);
      expect(book.countingDown, isEmpty, reason: 'no answer from the PC yet');
      book.countdown(run.id, 5, 'Notepad');
      expect(book.countingDown.single.target, 'Notepad');
      expect(book.countingDown.single.left(now), const Duration(seconds: 5));
      now = now.add(const Duration(seconds: 2));
      expect(book.countingDown.single.left(now), const Duration(seconds: 3));
      // The user changed window: the PC says so, the phone shows the new target.
      book.countdown(run.id, 3, 'Browser');
      expect(book.countingDown.single.target, 'Browser');
      now = now.add(const Duration(seconds: 4));
      expect(book.countingDown, isEmpty);
    });

    test('a countdown for a release this phone did not start is ignored', () async {
      await online();
      book.countdown('someone-else', 5, 'x');
      expect(book.countingDown, isEmpty);
    });

    test('a scan captured during the countdown joins the release, so the order holds', () async {
      final run = await started(['A', 'B']);
      book.countdown(run.id, 5, null);
      now = now.add(const Duration(seconds: 1));
      final c = await book.capture('C', 'qr');
      expect(c.state, ScanState.sent);
      expect(wire.sent.last, (3, run.id));
      expect(book.countingDown.single.count, 3);
    });

    test('a new scan joins until the local countdown expires', () async {
      final run = await started(['A']);
      book.countdown(run.id, 5, null);
      now = now.add(const Duration(milliseconds: 4800));
      await book.capture('B', 'qr');
      expect(wire.sent.last, (2, run.id));
      expect(book.countingDown.single.count, 2);

      now = now.add(const Duration(milliseconds: 200));
      await book.capture('C', 'qr');
      expect(wire.sent.last, (3, null));
    });

    test('cancel asks the PC, which hands the scans back; they stay backlog with one notice',
        () async {
      final run = await started(['A', 'B', 'C']);
      book.countdown(run.id, 5, 'Notepad');
      expect(book.canCancelRelease, isTrue);
      expect(book.cancelRelease(run), isTrue);
      expect(wire.cancelled, [run.id]);

      events.clear();
      await book.applyStatuses([
        (1, 'deferred', 'release_cancelled'),
        (2, 'deferred', 'release_cancelled'),
        (3, 'deferred', 'release_cancelled'),
      ]);
      await Future<void>.delayed(const Duration(milliseconds: 500));
      expect(book.backlog.map((s) => s.seq), [1, 2, 3], reason: 'same seq, back to the backlog');
      expect(book.backlog.every((s) => s.reason == 'release_cancelled'), isTrue);
      final pending = events.where((e) => e.outcome == Outcome.pending).toList();
      expect(pending, hasLength(1), reason: 'one notice, not three');
      expect(pending.single.reason, 'release_cancelled');
      expect(pending.single.pendingCount, 3);
      expect(book.countingDown, isEmpty);
      expect(await book.discard(1), isTrue);
    });

    test('cancel while the release is still being sent: nothing else leaves the phone', () async {
      await offlineScans(['A', 'B', 'C']);
      now = now.add(const Duration(minutes: 1));
      book.linkState('armed', null, 0, const []);
      book.linkReady((s, {release}) {
        wire.write(s, release: release);
        // The PC answers the first scan with the countdown, and the user taps "Cancel" while
        // the second one is being stored.
        if (s.seq == 1) {
          book.countdown(release!, 3, 'Notepad');
          Timer.run(() => book.cancelRelease(book.countingDown.single));
        }
        return true;
      }, canceller: wire.cancel);
      await book.release();

      expect(wire.cancelled, ['rel-1']);
      expect(wire.seqs, [1], reason: 'the PC would open a new countdown for a later one');
      expect(book.inFlight.map((s) => s.seq), [1]);
      expect(book.backlog.map((s) => (s.seq, s.reason)),
          [(2, 'release_cancelled'), (3, 'release_cancelled')]);
      expect((await store.scan(pc().id, 2))!.state, ScanState.unsent);
    });

    test('a scan captured after cancel, before the PC answers, is held', () async {
      final run = await started(['A']);
      book.countdown(run.id, 5, null);
      book.cancelRelease(run);
      events.clear();
      final b = await book.capture('B', 'qr');
      await settle();
      expect(wire.seqs, [1]);
      expect((b.state, b.reason), (ScanState.unsent, 'release_cancelled'));
      expect(events.map((e) => e.outcome), [Outcome.captured, Outcome.pending]);
    });

    test('no cancel for an older PC', () async {
      await offlineScans(['A']);
      now = now.add(const Duration(minutes: 1));
      await online(canCancel: false);
      final run = (await book.release())!;
      expect(book.canCancelRelease, isFalse);
      expect(book.cancelRelease(run), isFalse);
    });

    test('a focus change hands back the rest; the typed ones are not touched', () async {
      final run = await started(['A', 'B', 'C']);
      book.countdown(run.id, 3, 'Notepad');
      events.clear();
      await book.applyStatuses([(1, 'received', null), (1, 'typing', null)]);
      await book.applyStatuses([(1, 'typed', null)]);
      await book.applyStatuses([
        (2, 'deferred', 'focus_changed'),
        (3, 'deferred', 'focus_changed'),
      ]);
      await Future<void>.delayed(const Duration(milliseconds: 500));
      expect(book.backlog.map((s) => s.seq), [2, 3]);
      expect(book.backlog.first.reason, 'focus_changed');
      expect((await store.scan(pc().id, 1))!.state, ScanState.typed);
      // One typed scan of a release that did not finish typed: summary of 1.
      expect(events.where((e) => e.outcome == Outcome.sent && e.typedCount == 1), hasLength(1));
    });

    test('a finished release gives one summary and one sent event, not one per scan', () async {
      final run = await started(['A', 'B', 'C', 'D']);
      book.countdown(run.id, 3, null);
      events.clear();
      for (var q = 1; q <= 4; q++) {
        await book.applyStatuses([(q, 'received', null)]);
        await book.applyStatuses([(q, 'typing', null)]);
        await book.applyStatuses([(q, 'typed', null)]);
      }
      await settle();
      final sent = events.where((e) => e.outcome == Outcome.sent).toList();
      expect(sent, hasLength(1));
      expect(sent.single.typedCount, 4);
      expect(book.countingDown, isEmpty);
      expect(book.open, isEmpty);
    });

    test('a failure inside a release still speaks for itself', () async {
      final run = await started(['A', 'B']);
      book.countdown(run.id, 3, null);
      events.clear();
      await book.applyStatuses([(1, 'typed', null), (2, 'rejected', 'charset')]);
      await settle();
      expect(events.where((e) => e.outcome == Outcome.failed), hasLength(1));
      expect(events.where((e) => e.outcome == Outcome.sent).single.typedCount, 1);
    });

    test('a drop during the countdown forgets it; sync says what became of the scans', () async {
      final run = await started(['A', 'B']);
      book.countdown(run.id, 5, 'Notepad');
      book.linkLost();
      expect(book.countingDown, isEmpty);
      expect(book.unconfirmed, [1, 2], reason: 'sent, unconfirmed until sync');
      await online();
      events.clear();
      await book.applyStatuses([
        (1, 'deferred', 'release_cancelled'),
        (2, 'deferred', 'release_cancelled'),
      ]);
      expect(book.backlog.map((s) => s.seq), [1, 2]);
    });

    test('a sync that reports many typed scans is one beep', () async {
      await online();
      await book.capture('A', 'qr');
      await book.capture('B', 'qr');
      await book.capture('C', 'qr');
      book.linkLost();
      await online();
      events.clear();
      await book.applyStatuses([(1, 'typed', null), (2, 'typed', null), (3, 'typed', null)]);
      await settle();
      final sent = events.where((e) => e.outcome == Outcome.sent).toList();
      expect(sent, hasLength(1));
      expect(sent.single.typedCount, 3);
    });
  });

  group('uncertain scans', () {
    Future<ScanRecord> uncertain(String code) async {
      await online();
      final s = await book.capture(code, 'qr');
      await book.applyStatuses([(s.seq, 'uncertain', 'crashed')]);
      return s;
    }

    test('Resend makes a new scan with a new seq; the old one is never sent again', () async {
      final old = await uncertain('A');
      expect(book.uncertain.map((s) => s.seq), [old.seq]);
      wire.sent.clear();

      final fresh = (await book.resend(old.seq))!;
      expect(fresh.seq, isNot(old.seq));
      expect(fresh.resentOf, old.seq);
      expect(fresh.code, 'A');
      expect(fresh.state, ScanState.unsent);
      expect(book.uncertain, isEmpty, reason: 'handled: no longer offered');
      expect((await store.scan(pc().id, old.seq))!.state, ScanState.uncertain);

      // It is typed only after an explicit release, with the countdown.
      expect(wire.sent, isEmpty);
      await book.release(seqs: [fresh.seq]);
      expect(wire.sent, [(fresh.seq, 'rel-1')]);
      expect(wire.seqs, isNot(contains(old.seq)));
    });

    test('Resend keeps the profile the scan was captured with', () async {
      await online();
      final s = await store.capture(pc().id, 'P', 'qr', now, profile: 'inventory');
      s.state = ScanState.uncertain;
      await store.updateScan(s);
      await book.load();
      final fresh = (await book.resend(s.seq))!;
      expect(fresh.profile, 'inventory');
    });

    test('Resend only applies to an uncertain scan', () async {
      await online();
      final s = await book.capture('A', 'qr');
      expect(await book.resend(s.seq), isNull);
      expect(await book.resend(999), isNull);
    });

    test('Mark as typed settles it without sending anything', () async {
      final old = await uncertain('A');
      wire.sent.clear();
      expect(await book.markTyped(old.seq), isTrue);
      final s = (await store.scan(pc().id, old.seq))!;
      expect(s.state, ScanState.typed);
      expect(s.reason, 'marked_typed');
      expect(book.uncertain, isEmpty);
      expect(wire.sent, isEmpty);
      expect(await book.markTyped(old.seq), isFalse, reason: 'already settled');
    });

    test('an uncertain scan stays offered after a restart until it is handled', () async {
      final old = await uncertain('A');
      final reopened = ScanBook(store, pc());
      await reopened.load();
      expect(reopened.uncertain.map((s) => s.seq), [old.seq]);
      reopened.dispose();
    });
  });

  test('upgrading a version 3 database adds resent_of and keeps the scans', () async {
    final dir = await Directory.systemTemp.createTemp('bb-mig4');
    addTearDown(() => dir.delete(recursive: true));
    final path = '${dir.path}/beepbridge.db';
    final old = await databaseFactoryFfi.openDatabase(
      path,
      options: OpenDatabaseOptions(
        version: 3,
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
              batch INTEGER NOT NULL DEFAULT 0,
              PRIMARY KEY (pc_id, seq)
            )''');
        },
      ),
    );
    await old.insert('scans', {
      'pc_id': 'ef' * 16,
      'seq': 9,
      'code': 'V3',
      'format': 'qr',
      'captured_at': 1,
      'state': 'uncertain',
      'updated_at': 1,
      'batch': 2,
    });
    await old.close();

    final upgraded = await Store.open(factory: databaseFactoryFfi, path: path);
    final s = (await upgraded.scan('ef' * 16, 9))!;
    expect((s.code, s.batch, s.resentOf), ('V3', 2, null));
    expect((await upgraded.openUncertain('ef' * 16)).map((e) => e.seq), [9]);
    await upgraded.close();
  });
}
