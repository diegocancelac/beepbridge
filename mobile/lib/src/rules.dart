// Pure rules of the phone: scan state transitions, the send decision and the feedback
// for each outcome. No I/O here, so all of it is unit tested.

import 'model.dart';

/// What the user is told about a scan (SPEC §9.2).
enum Outcome {
  /// Code accepted by the scanner.
  captured,

  /// The PC reported `typed`. The only outcome that plays the sent sound.
  sent,

  /// Not typed; the phone holds it.
  pending,

  /// `rejected`, `failed` or `uncertain`.
  failed,
}

enum Sound { sent, pending, failed }

enum Haptic { tick, twoPulses, longPulse }

enum Notice {
  /// The aim frame flashes.
  flash,

  /// The row turns to the typed icon.
  row,

  /// Amber snackbar, shown even with sound and vibration off.
  pendingSnackbar,

  /// Red snackbar, persistent until dismissed, shown even with sound and vibration off.
  failedSnackbar,
}

class FeedbackSpec {
  const FeedbackSpec(this.sound, this.haptic, this.notice);

  final Sound? sound;
  final Haptic? haptic;
  final Notice notice;
}

FeedbackSpec feedbackFor(Outcome o) => switch (o) {
      Outcome.captured => const FeedbackSpec(null, Haptic.tick, Notice.flash),
      Outcome.sent => const FeedbackSpec(Sound.sent, null, Notice.row),
      Outcome.pending =>
        const FeedbackSpec(Sound.pending, Haptic.twoPulses, Notice.pendingSnackbar),
      Outcome.failed =>
        const FeedbackSpec(Sound.failed, Haptic.longPulse, Notice.failedSnackbar),
    };

/// Result of applying a PC status to a scan.
class Transition {
  const Transition(this.state, this.reason, this.outcome);

  final ScanState state;
  final String? reason;

  /// Feedback to give, or `null` when the change is silent.
  final Outcome? outcome;
}

/// Applies a status from `ack` or `sync` (SPEC §6.2). Returns `null` when the scan must not
/// change: it is already final (a late or repeated message never undoes an end state).
Transition? applyStatus(ScanState current, String status, String? reason) {
  if (current.isFinal) return null;
  switch (status) {
    case 'received':
    case 'typing':
      // A scan the phone already handed back stays with the phone.
      if (current == ScanState.unsent) return null;
      return Transition(ScanState.queued, null, null);
    case 'typed':
      return const Transition(ScanState.typed, null, Outcome.sent);
    case 'deferred':
    case 'unknown':
      // The PC guarantees it has not typed it and will not type it unless sent again.
      return Transition(ScanState.unsent, reason ?? status, Outcome.pending);
    case 'rejected':
      return Transition(ScanState.rejected, reason, Outcome.failed);
    case 'failed':
      return Transition(ScanState.failed, reason, Outcome.failed);
    case 'uncertain':
      return Transition(ScanState.uncertain, reason, Outcome.failed);
    case 'cancelled':
      return Transition(ScanState.discarded, null, null);
    default:
      // Unknown status from a newer PC: keep waiting rather than guess.
      return null;
  }
}

/// Connection facts the send decision needs.
class LinkView {
  const LinkView({
    required this.ready,
    required this.typing,
    required this.suspect,
    required this.hasBacklog,
  });

  /// Connected, `hello` answered by `welcome` and `sync` processed.
  final bool ready;

  /// `armed`, `paused` or `unavailable`.
  final String typing;

  /// A scan got no `received` within 3 s (SPEC §6.4).
  final bool suspect;

  /// Some scan for this PC is [ScanState.unsent].
  final bool hasBacklog;
}

/// Whether a new capture is sent now, or why it is kept as pending (phase 1: backlog can
/// only be discarded, and new scans queue behind it, SPEC §6.6 rule 4).
String? pendingReason(LinkView l, {String? typingReason}) {
  if (!l.ready) return 'offline';
  if (l.hasBacklog) return 'backlog';
  if (l.suspect) return 'no_reply';
  if (l.typing != 'armed') return typingReason ?? l.typing;
  return null;
}

/// Scans that may already have been typed: the warning count when forgetting a PC.
int sentUnconfirmedCount(Iterable<ScanRecord> scans) =>
    scans.where((s) => s.state.isSentUnconfirmed).length;

/// `seq` values to list in `hello.unconfirmed`.
List<int> unconfirmedSeqs(Iterable<ScanRecord> scans) =>
    [for (final s in scans) if (s.state.isSentUnconfirmed) s.seq]..sort();
