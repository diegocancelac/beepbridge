import 'package:beepbridge/src/model.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:flutter_test/flutter_test.dart';

ScanRecord scan(int seq, ScanState state) => ScanRecord(
      pcId: 'pc',
      seq: seq,
      code: 'C$seq',
      format: 'qr',
      capturedAt: DateTime(2026),
      state: state,
    );

void main() {
  group('feedback mapping (SPEC §9.2)', () {
    test('only a typed scan plays the sent sound', () {
      expect(feedbackFor(Outcome.sent).sound, Sound.sent);
      for (final o in [Outcome.pending, Outcome.failed, Outcome.captured]) {
        expect(feedbackFor(o).sound, isNot(Sound.sent), reason: '$o');
      }
    });

    test('pending and failed have their own sound, vibration and visible notice', () {
      final p = feedbackFor(Outcome.pending);
      final f = feedbackFor(Outcome.failed);
      expect(p.sound, Sound.pending);
      expect(f.sound, Sound.failed);
      expect(p.haptic, isNot(f.haptic));
      expect(p.notice, Notice.pendingSnackbar);
      expect(f.notice, Notice.failedSnackbar);
    });

    test('capture gives one pulse, unlike pending and failed, and flashes', () {
      final c = feedbackFor(Outcome.captured);
      expect(c.sound, isNull);
      expect(c.haptic, Haptic.pulse);
      expect(c.haptic, isNot(feedbackFor(Outcome.pending).haptic));
      expect(c.haptic, isNot(feedbackFor(Outcome.failed).haptic));
      expect(c.notice, Notice.flash);
    });
  });

  group('two classes of pending scans', () {
    test('unsent can be discarded, sent-unconfirmed cannot', () {
      expect(ScanState.unsent.canDiscard, isTrue);
      expect(ScanState.unsent.isSentUnconfirmed, isFalse);
      for (final s in [ScanState.sent, ScanState.queued]) {
        expect(s.canDiscard, isFalse, reason: '$s');
        expect(s.isSentUnconfirmed, isTrue, reason: '$s');
      }
      for (final s in ScanState.values.where((s) => s.isFinal)) {
        expect(s.canDiscard, isFalse, reason: '$s');
      }
    });

    test('hello.unconfirmed lists only sent-unconfirmed scans', () {
      final scans = [
        scan(4, ScanState.queued),
        scan(1, ScanState.unsent),
        scan(2, ScanState.sent),
        scan(3, ScanState.typed),
      ];
      expect(unconfirmedSeqs(scans), [2, 4]);
      expect(sentUnconfirmedCount(scans), 2);
    });
  });

  group('applyStatus', () {
    test('sync resolves a sent-unconfirmed scan', () {
      expect(applyStatus(ScanState.sent, 'typed', null)!.state, ScanState.typed);
      expect(applyStatus(ScanState.sent, 'typed', null)!.outcome, Outcome.sent);
      final unknown = applyStatus(ScanState.queued, 'unknown', null)!;
      expect(unknown.state, ScanState.unsent, reason: 'the PC never got it: back to the phone');
      expect(unknown.outcome, Outcome.pending);
      final uncertain = applyStatus(ScanState.sent, 'uncertain', 'crashed')!;
      expect(uncertain.state, ScanState.uncertain);
      expect(uncertain.reason, 'crashed');
      expect(uncertain.outcome, Outcome.failed);
      final received = applyStatus(ScanState.sent, 'received', null)!;
      expect(received.state, ScanState.queued, reason: 'still sent-unconfirmed');
      expect(received.outcome, isNull);
    });

    test('deferred hands the scan back as unsent with its reason', () {
      final t = applyStatus(ScanState.queued, 'deferred', 'screen_locked')!;
      expect(t.state, ScanState.unsent);
      expect(t.reason, 'screen_locked');
      expect(t.outcome, Outcome.pending);
    });

    test('rejected and failed are final failures', () {
      expect(applyStatus(ScanState.queued, 'rejected', 'charset')!.state, ScanState.rejected);
      expect(applyStatus(ScanState.queued, 'failed', null)!.outcome, Outcome.failed);
    });

    test('a final state never changes, so a late ack cannot undo it', () {
      for (final s in ScanState.values.where((s) => s.isFinal)) {
        for (final st in ['received', 'typed', 'deferred', 'unknown', 'failed']) {
          expect(applyStatus(s, st, null), isNull, reason: '$s <- $st');
        }
      }
    });

    test('a scan handed back is not pulled back into the PC queue', () {
      expect(applyStatus(ScanState.unsent, 'received', null), isNull);
    });

    test('an unknown status from a newer PC keeps the scan waiting', () {
      expect(applyStatus(ScanState.sent, 'teleported', null), isNull);
    });
  });

  group('send decision', () {
    LinkView v({bool ready = true, String typing = 'armed', bool suspect = false, bool backlog = false}) =>
        LinkView(ready: ready, typing: typing, suspect: suspect, hasBacklog: backlog);

    test('live only when connected, armed, trusted and without backlog', () {
      expect(pendingReason(v()), isNull);
      expect(pendingReason(v(ready: false)), 'offline');
      expect(pendingReason(v(backlog: true)), 'backlog');
      expect(pendingReason(v(suspect: true)), 'no_reply');
      expect(pendingReason(v(typing: 'paused')), 'paused');
      expect(pendingReason(v(typing: 'unavailable'), typingReason: 'screen_locked'), 'screen_locked');
    });
  });
}
