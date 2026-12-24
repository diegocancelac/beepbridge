import 'dart:async';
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

void main() {
  sqfliteFfiInit();
  late Store store;
  late ScanBook book;
  late List<FeedbackEvent> events;
  late List<ScanRecord> written;
  late StreamSubscription<FeedbackEvent> sub;
  // These tests are about the phase 1 rules; the grace window has its own tests.
  var grace = Duration.zero;

  Future<void> settle() => Future<void>.delayed(Duration.zero);

  setUp(() async {
    store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    await store.savePc(pc());
    grace = Duration.zero;
    book = ScanBook(store, pc(),
        receivedTimeout: const Duration(milliseconds: 50), graceWindow: () => grace);
    await book.load();
    events = [];
    written = [];
    sub = book.feedback.listen(events.add);
  });

  tearDown(() async {
    await sub.cancel();
    book.dispose();
    await store.close();
  });

  Future<void> goOnline() async {
    book.linkState('armed', null, 0, const []);
    book.linkReady((s, {release}) {
      written.add(s.copy());
      return true;
    });
  }

  List<Outcome> outcomes() => [for (final e in events) e.outcome];

  test('seq is persisted and increases before the scan is shown', () async {
    final a = await book.capture('A', 'qr');
    final b = await book.capture('B', 'qr');
    expect([a.seq, b.seq], [1, 2]);
    expect(await store.nextSeq(pc().id), 3);
  });

  test('offline capture is unsent, discardable and gives pending feedback', () async {
    final s = await book.capture('A', 'qr');
    await settle();
    expect(s.state, ScanState.unsent);
    expect(s.reason, 'offline');
    expect(outcomes(), [Outcome.captured, Outcome.pending]);
    expect(events.last.pendingCount, 1);
    expect(await book.discard(s.seq), isTrue);
    expect((await store.scan(pc().id, s.seq))!.state, ScanState.discarded);
  });

  test('a scan is stored as sent before its bytes are written', () async {
    // The app dies right after the bytes leave: the record must already say "sent", so
    // the scan is never offered for discard while the PC may type it.
    book.linkState('armed', null, 0, const []);
    book.linkReady((s, {release}) {
      written.add(s.copy());
      throw StateError('crash right after writing');
    });
    await expectLater(book.capture('A', 'qr'), throwsStateError);
    final seq = written.single.seq;
    expect((await store.scan(pc().id, seq))!.state, ScanState.sent);
    final reopened = ScanBook(store, pc());
    await reopened.load();
    expect(await reopened.discard(seq), isFalse);
    expect(reopened.unconfirmed, [seq]);
    reopened.dispose();
  });

  test('sent-unconfirmed cannot be discarded; sync decides', () async {
    await goOnline();
    final s = await book.capture('A', 'qr');
    expect(written.single.seq, s.seq);
    book.linkLost();
    expect(await book.discard(s.seq), isFalse, reason: 'the PC may have typed it');
    expect(book.unconfirmed, [s.seq]);

    // Reconnect: the PC says it never received it, so it becomes unsent.
    await goOnline();
    await book.applyStatuses([(s.seq, 'unknown', null)]);
    final now = (await store.scan(pc().id, s.seq))!;
    expect(now.state, ScanState.unsent);
    expect(await book.discard(s.seq), isTrue);
  });

  test('sync reporting typed shows the scan as sent with the sent outcome', () async {
    await goOnline();
    final s = await book.capture('A', 'qr');
    await book.applyStatuses([(s.seq, 'received', null)]);
    expect((await store.scan(pc().id, s.seq))!.state, ScanState.queued);
    book.linkLost();
    await goOnline();
    events.clear();
    await book.applyStatuses([(s.seq, 'typed', null)]);
    await settle();
    expect((await store.scan(pc().id, s.seq))!.state, ScanState.typed);
    expect(outcomes(), [Outcome.sent]);
    expect(book.unconfirmed, isEmpty);
  });

  test('uncertain from sync is a failure outcome and never resent', () async {
    await goOnline();
    final s = await book.capture('A', 'qr');
    events.clear();
    await book.applyStatuses([(s.seq, 'uncertain', 'crashed')]);
    await settle();
    expect(outcomes(), [Outcome.failed]);
    expect(book.open, isEmpty);
    expect(written.length, 1);
  });

  test('while unsent scans exist, new captures queue behind them', () async {
    final first = await book.capture('A', 'qr');
    await goOnline();
    final second = await book.capture('B', 'qr');
    expect(first.state, ScanState.unsent);
    expect(second.state, ScanState.unsent);
    expect(second.reason, 'backlog');
    expect(written, isEmpty, reason: 'nothing typed while a backlog exists');
    expect(await book.discardAllUnsent(), 2);
    final third = await book.capture('C', 'qr');
    expect(third.state, ScanState.sent);
  });

  test('no received in time marks the link suspect; the scan stays unconfirmed', () async {
    await goOnline();
    final s = await book.capture('A', 'qr');
    await Future<void>.delayed(const Duration(milliseconds: 120));
    expect(book.suspect, isTrue);
    expect(events.last.outcome, Outcome.pending);
    expect(events.last.reason, 'no_reply');
    expect(await book.discard(s.seq), isFalse);
    // The next capture is not sent while suspect.
    final next = await book.capture('B', 'qr');
    expect(next.state, ScanState.unsent);
    expect(next.reason, 'no_reply');
    // A late received clears it.
    await book.applyStatuses([(s.seq, 'received', null)]);
    expect(book.suspect, isFalse);
  });

  test('deferred while queued returns the scan to the phone', () async {
    await goOnline();
    final s = await book.capture('A', 'qr');
    await book.applyStatuses([(s.seq, 'received', null), (s.seq, 'deferred', 'paused')]);
    final r = (await store.scan(pc().id, s.seq))!;
    expect(r.state, ScanState.unsent);
    expect(r.reason, 'paused');
  });

  test('a paused PC keeps new scans as pending', () async {
    await goOnline();
    book.linkState('paused', 'paused', 0, const []);
    final s = await book.capture('A', 'qr');
    expect(s.state, ScanState.unsent);
    expect(s.reason, 'paused');
    expect(written, isEmpty);
  });

  /// A scan the PC could not vouch for.
  Future<int> uncertainScan(String code) async {
    await goOnline();
    final s = await book.capture(code, 'qr');
    await book.applyStatuses([(s.seq, 'uncertain', 'crashed')]);
    written.clear();
    return s.seq;
  }

  test('Resend tapped twice makes one new scan', () async {
    final seq = await uncertainScan('A');
    final both = await Future.wait([book.resend(seq), book.resend(seq)]);
    expect(both.nonNulls.length, 1);
    expect([for (final s in book.backlog) s.resentOf], [seq]);
    // Nor later, while the new one waits or after it was thrown away.
    expect(await book.resend(seq), isNull);
    expect(await book.discard(both.nonNulls.single.seq), isTrue);
    expect(await book.resend(seq), isNull);
    expect(await book.markTyped(seq), isFalse);
  });

  test('Resend and Mark as typed at once: only the first one counts', () async {
    final a = await uncertainScan('A');
    final resent = book.resend(a);
    final marked = book.markTyped(a);
    expect(await resent, isNotNull);
    expect(await marked, isFalse);
    expect((await store.scan(pc().id, a))!.state, ScanState.uncertain);
    await book.discardAllUnsent();

    final b = await uncertainScan('B');
    final marked2 = book.markTyped(b);
    final resent2 = book.resend(b);
    expect(await marked2, isTrue);
    expect(await resent2, isNull);
    expect((await store.scan(pc().id, b))!.state, ScanState.typed);
    expect(book.backlog, isEmpty);
  });

  test('a scan discarded while Send all runs is either not sent or not discarded', () async {
    final seqs = <int>[for (final c in ['A', 'B', 'C']) (await book.capture(c, 'qr')).seq];
    Future<bool>? discarded;
    book.linkState('armed', null, 0, const []);
    book.linkReady((s, {release}) {
      // The user discards the last one while the first is on its way out.
      discarded ??= book.discard(seqs.last);
      written.add(s.copy());
      return true;
    });
    await book.release();

    expect(await discarded, isFalse, reason: 'by then it has gone to the PC');
    expect([for (final s in written) s.seq], seqs);
    expect((await store.scan(pc().id, seqs.last))!.state, ScanState.sent);
  });

  test('a scan discarded before Send all is left out of it', () async {
    final a = await book.capture('A', 'qr');
    final b = await book.capture('B', 'qr');
    await goOnline();
    final discarded = book.discard(b.seq);
    await book.release();
    expect(await discarded, isTrue);
    expect([for (final s in written) s.seq], [a.seq]);
    expect((await store.scan(pc().id, b.seq))!.state, ScanState.discarded);
  });

  test('forgetting the PC counts sent-unconfirmed scans for the warning', () async {
    await goOnline();
    await book.capture('A', 'qr');
    await book.capture('B', 'qr');
    book.linkLost();
    await book.capture('C', 'qr');
    final open = await store.openScans(pc().id);
    expect(sentUnconfirmedCount(open), 2);
    await store.forgetPc(pc().id);
    expect(await store.openScans(pc().id), isEmpty);
    expect(await store.pcs(), isEmpty);
  });
}
