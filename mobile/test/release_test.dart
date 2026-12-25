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

/// The real store, counting how many times scan states are saved.
class SpyStore implements Store {
  SpyStore(this.inner);

  final Store inner;

  /// One entry per save: the seqs it left stored as `sent`.
  final saves = <List<int>>[];

  Set<int> get storedAsSent => {for (final s in saves) ...s};

  /// Runs once, after the next save has reached the disk and before the caller goes on.
  Future<void> Function()? afterSave;

  Future<void> _saved(Iterable<ScanRecord> scans) async {
    saves.add([for (final s in scans) if (s.state == ScanState.sent) s.seq]);
    final hook = afterSave;
    afterSave = null;
    await hook?.call();
  }

  @override
  Future<void> updateScan(ScanRecord s) async {
    await inner.updateScan(s);
    await _saved([s]);
  }

  @override
  Future<void> updateScans(List<ScanRecord> scans) async {
    await inner.updateScans(scans);
    await _saved(scans);
  }

  @override
  Future<Map<String, String>> readSettings() => inner.readSettings();

  @override
  Future<List<ScanRecord>> openScans(String pcId) => inner.openScans(pcId);

  @override
  Future<List<ScanRecord>> recent(String pcId, {int limit = 50}) =>
      inner.recent(pcId, limit: limit);

  @override
  Future<List<ScanRecord>> openUncertain(String pcId) => inner.openUncertain(pcId);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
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

  /// How far the phone's clock was moved: the monotonic one does not follow.
  var moved = Duration.zero;
  late DateTime start;

  /// The user, or the network, sets the phone's clock. No time passes.
  void setClock(Duration by) {
    now = now.add(by);
    moved += by;
  }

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
    start = now;
    moved = Duration.zero;
    grace = const Duration(seconds: 10);
    ids = 0;
    store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(pc());
    book = ScanBook(
      store,
      pc(),
      clock: () => now,
      monotonic: () => now.difference(start) - moved,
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

  group('the phone\'s clock', () {
    /// Two scans taken with no connection, [ago] before it is back.
    Future<void> heldFor(Duration ago) async {
      await offlineScans(['A', 'B']);
      now = now.add(ago);
    }

    Future<void> expectHeld() async {
      await online();
      expect(wire.sent, isEmpty);
      expect(book.backlog.map((s) => s.seq), [1, 2]);
    }

    test('set back an hour: an old queue does not pass for a recent one', () async {
      await heldFor(const Duration(minutes: 1));
      setClock(const Duration(hours: -1));
      await expectHeld();
    });

    test('set back just enough to look recent: still backlog', () async {
      await heldFor(const Duration(seconds: 30));
      setClock(const Duration(seconds: -28));
      await expectHeld();
    });

    test('set back with no time passed: a negative age is not a recent one', () async {
      await heldFor(Duration.zero);
      setClock(const Duration(seconds: -1));
      await expectHeld();
    });

    // The same as a phone that slept, where the monotonic clock stands still.
    test('set forward: backlog', () async {
      await heldFor(const Duration(seconds: 1));
      setClock(const Duration(hours: 1));
      await expectHeld();
    });

    test('a scan from before the app restarted waits to be sent by hand', () async {
      await offlineScans(['A', 'B']);
      final again = ScanBook(store, pc(),
          clock: () => now,
          monotonic: () => now.difference(start) - moved,
          graceWindow: () => grace);
      addTearDown(again.dispose);
      await again.load();
      again.linkState('armed', null, 0, const []);
      again.linkReady(wire.write);
      await settle();
      expect(wire.sent, isEmpty);
      expect(again.backlog.map((s) => s.seq), [1, 2]);

      await again.release();
      expect(wire.seqs, [1, 2]);
    });

    test('the age counts from when the code was read, not from when it was stored', () async {
      final read = book.stamp();
      // Its fields take a while, and meanwhile the clock is set back.
      now = now.add(const Duration(seconds: 15));
      setClock(const Duration(seconds: -14));
      await book.capture('A', 'qr', read: read);
      await online();
      expect(wire.sent, isEmpty);
      expect(book.backlog, hasLength(1));
    });

    /// One scan released, with its countdown announced if [answered].
    Future<ReleaseRun> released({bool answered = true}) async {
      await offlineScans(['A']);
      now = now.add(const Duration(minutes: 1));
      await online();
      final run = (await book.release())!;
      if (answered) book.countdown(run.id, 5, null);
      return run;
    }

    for (final answered in [true, false]) {
      final which = answered ? 'that is over' : 'the PC never answered';
      test('set back: a new scan does not join a release $which', () async {
        await released(answered: answered);
        now = now.add(const Duration(seconds: 8));
        setClock(const Duration(hours: -1));
        expect(book.countingDown, isEmpty);
        await book.capture('B', 'qr');
        expect(wire.sent.last, (2, null));
      });
    }

    test('setting it during a countdown neither ends the countdown nor stretches it', () async {
      final run = await released();
      now = now.add(const Duration(seconds: 1));
      setClock(const Duration(hours: 1));
      await book.capture('B', 'qr');
      expect(wire.sent.last, (2, run.id));
      setClock(const Duration(hours: -2));
      expect(book.countingDown.single.left, const Duration(seconds: 4));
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

  group('saving a release', () {
    late SpyStore spy;
    late ScanBook spied;

    /// [n] scans old enough to be backlog, on a book whose saves are watched.
    Future<void> backlog(int n, {Duration receivedTimeout = const Duration(seconds: 30)}) async {
      await offlineScans([for (var i = 0; i < n; i++) 'C$i']);
      now = now.add(const Duration(minutes: 1));
      spy = SpyStore(store);
      spied = ScanBook(spy, pc(),
          clock: () => now,
          receivedTimeout: receivedTimeout,
          graceWindow: () => grace,
          releaseId: () => 'rel-${++ids}');
      addTearDown(spied.dispose);
      await spied.load();
    }

    void connect(ScanWriter writer) {
      spied.linkState('armed', null, 0, const []);
      spied.linkReady(writer, canceller: wire.cancel);
    }

    test('200 scans: saved once, then written in order with nothing in between', () async {
      await backlog(maxRelease);
      var turned = false;
      final unsaved = <int>[];
      final late = <int>[];
      connect((s, {release}) {
        // Runs as soon as the sender gives up its turn.
        if (wire.sent.isEmpty) scheduleMicrotask(() => turned = true);
        if (turned) late.add(s.seq);
        if (!spy.storedAsSent.contains(s.seq)) unsaved.add(s.seq);
        return wire.write(s, release: release);
      });
      await settle();
      spy.saves.clear();

      await spied.release();

      expect(spy.saves, hasLength(1));
      expect(wire.seqs, [for (var q = 1; q <= maxRelease; q++) q]);
      expect({for (final (_, r) in wire.sent) r}, {'rel-1'});
      expect(unsaved, isEmpty, reason: 'nothing is written before it is stored as sent');
      expect(late, isEmpty, reason: 'no await between two writes');
    });

    Future<List<(int, ScanState, String?)>> stored(int n) async => [
          for (var q = 1; q <= n; q++)
            await store.scan(pc().id, q).then((s) => (q, s!.state, s.reason)),
        ];

    for (final replaced in [false, true]) {
      final what = replaced ? 'replaced' : 'lost';
      test('the connection is $what while saving: nothing is written, all go back', () async {
        await backlog(3);
        connect(wire.write);
        await settle();
        final before = [for (final s in spied.backlog) (s.seq, s.state, s.reason)];
        final second = Wire();
        spy.afterSave = () async {
          spied.linkLost();
          if (replaced) connect(second.write);
        };
        final seen = <FeedbackEvent>[];
        final listening = spied.feedback.listen(seen.add);
        addTearDown(listening.cancel);

        expect(await spied.release(), isNull);
        await settle();

        expect(wire.sent, isEmpty);
        expect(second.sent, isEmpty);
        expect([for (final s in spied.backlog) (s.seq, s.state, s.reason)], before);
        expect(await stored(3), before);
        expect(seen.map((e) => (e.outcome, e.reason, e.pendingCount)),
            [(Outcome.pending, 'offline', 3)]);
      });
    }

    test('a write that fails stays sent; the ones after it go back', () async {
      await backlog(5);
      final tried = <int>[];
      connect((s, {release}) {
        tried.add(s.seq);
        return s.seq != 3;
      });
      await settle();
      final why = spied.backlog.first.reason;

      final run = (await spied.release())!;

      expect(tried, [1, 2, 3]);
      expect(run.count, 3);
      expect(await stored(5), [
        (1, ScanState.sent, null),
        (2, ScanState.sent, null),
        (3, ScanState.sent, null),
        (4, ScanState.unsent, why),
        (5, ScanState.unsent, why),
      ]);
      expect(spied.backlog.map((s) => s.seq), [4, 5]);
    });

    test('the app dies between saving and writing: sync gives the scans back', () async {
      await backlog(3);
      connect(wire.write);
      await settle();
      final saved = Completer<void>();
      spy.afterSave = () {
        saved.complete();
        return Completer<void>().future; // Nothing after the save ever runs.
      };
      unawaited(spied.release());
      await saved.future;
      expect(wire.sent, isEmpty);

      // The app starts again on the same database.
      final again = ScanBook(store, pc(), clock: () => now, graceWindow: () => grace);
      addTearDown(again.dispose);
      await again.load();
      expect(again.unconfirmed, [1, 2, 3], reason: 'listed in hello');
      await again.applyStatuses([for (var q = 1; q <= 3; q++) (q, 'unknown', null)]);
      again.linkState('armed', null, 0, const []);
      again.linkReady(wire.write);
      await settle();

      expect(again.backlog.map((s) => (s.seq, s.reason)),
          [(1, 'unknown'), (2, 'unknown'), (3, 'unknown')]);
      expect(wire.sent, isEmpty, reason: 'they wait for a new release');
    });

    // A release is written at once and the PC answers one scan at a time, after saving it.

    test('answers that are still coming, or waiting to be processed, are not silence', () async {
      await backlog(5, receivedTimeout: const Duration(seconds: 1));
      connect(wire.write);
      final seen = <FeedbackEvent>[];
      final listening = spied.feedback.listen(seen.add);
      addTearDown(listening.cancel);
      await settle();
      await spied.release();

      // The PC takes longer than the timeout to get through them.
      for (var q = 1; q <= 5; q++) {
        await Future<void>.delayed(const Duration(milliseconds: 300));
        spied.heard([q]);
      }
      // And the phone longer still to process what has arrived.
      await Future<void>.delayed(const Duration(milliseconds: 1500));

      expect(spied.suspect, isFalse);
      expect(seen.where((e) => e.outcome == Outcome.pending), isEmpty);
    });

    test('a PC that stops answering a release gives one notice, not one per scan', () async {
      await backlog(5, receivedTimeout: const Duration(milliseconds: 100));
      connect(wire.write);
      final seen = <FeedbackEvent>[];
      final listening = spied.feedback.listen(seen.add);
      addTearDown(listening.cancel);
      await settle();
      await spied.release();
      spied.heard([1]);

      await until(() => spied.suspect);
      await Future<void>.delayed(const Duration(milliseconds: 300));

      expect(seen.where((e) => e.outcome == Outcome.pending).map((e) => e.reason), ['no_reply']);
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
      expect(book.countingDown.single.left, const Duration(seconds: 5));
      now = now.add(const Duration(seconds: 2));
      expect(book.countingDown.single.left, const Duration(seconds: 3));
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

    test('cancel tapped as soon as the countdown arrives reaches the PC after every scan',
        () async {
      await offlineScans(['A', 'B', 'C']);
      now = now.add(const Duration(minutes: 1));
      book.linkState('armed', null, 0, const []);
      final line = <Object>[];
      book.linkReady((s, {release}) {
        line.add(s.seq);
        // The PC answers the first scan with the countdown, and the user taps "Cancel" at once.
        if (s.seq == 1) {
          book.countdown(release!, 3, 'Notepad');
          Timer.run(() => book.cancelRelease(book.countingDown.single));
        }
        return true;
      }, canceller: (id) {
        line.add(id);
        return true;
      });
      await book.release();
      await until(() => line.length == 4);

      // So the PC hands back all of them, and no later scan opens another countdown.
      expect(line, [1, 2, 3, 'rel-1']);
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
