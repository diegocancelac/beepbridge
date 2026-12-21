// Pure rules of the phone: scan state transitions, the send decision and the feedback
// for each outcome. No I/O here, so all of it is unit tested.

import 'dart:ui' show Offset, Rect, Size;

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

enum Haptic { pulse, twoPulses, longPulse }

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
      Outcome.captured => const FeedbackSpec(null, Haptic.pulse, Notice.flash),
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

// Scanner rules (SPEC §9.1) ------------------------------------------------------------

/// Where a barcode seen by the camera sits on the preview, with the preview showing the
/// image with `BoxFit.cover`.
///
/// [corners] are in image coordinates; [imageSize] is the size of that image. If the
/// image must be turned by [quarterTurns] clockwise quarter turns to match the way the
/// preview is shown, the corners are turned the same way first. Returns the centre of the
/// bounding box of the corners in preview coordinates, or `null` when there are no
/// corners to judge by.
Offset? centreOnPreview(
  List<Offset> corners,
  Size imageSize,
  Size previewSize, {
  int quarterTurns = 0,
}) {
  if (corners.isEmpty || imageSize.isEmpty || previewSize.isEmpty) return null;
  final w = imageSize.width;
  final h = imageSize.height;
  final turns = quarterTurns % 4;
  Offset turn(Offset p) => switch (turns) {
        1 => Offset(h - p.dy, p.dx),
        2 => Offset(w - p.dx, h - p.dy),
        3 => Offset(p.dy, w - p.dx),
        _ => p,
      };
  final shown = turns.isOdd ? Size(h, w) : imageSize;
  final scale = (previewSize.width / shown.width) > (previewSize.height / shown.height)
      ? previewSize.width / shown.width
      : previewSize.height / shown.height;
  final dx = (previewSize.width - shown.width * scale) / 2;
  final dy = (previewSize.height - shown.height * scale) / 2;
  var minX = double.infinity, minY = double.infinity;
  var maxX = -double.infinity, maxY = -double.infinity;
  for (final c in corners) {
    final p = turn(c);
    final x = p.dx * scale + dx;
    final y = p.dy * scale + dy;
    if (x < minX) minX = x;
    if (x > maxX) maxX = x;
    if (y < minY) minY = y;
    if (y > maxY) maxY = y;
  }
  return Offset((minX + maxX) / 2, (minY + maxY) / 2);
}

/// Whether a code is inside the aim window: its centre on the preview is in [aim]. A code
/// whose platform gives no corners cannot be judged, so it is accepted rather than never
/// scanned.
bool aimAccepts(
  List<Offset> corners,
  Size imageSize,
  Size previewSize,
  Rect aim, {
  int quarterTurns = 0,
}) {
  if (corners.isEmpty) return true;
  final c = centreOnPreview(corners, imageSize, previewSize, quarterTurns: quarterTurns);
  return c != null && aim.contains(c);
}

/// Index of the candidate closest to [aim]'s centre, or `-1` for none. A candidate is its
/// centre on the preview, or `null` when it has no corners (it ranks after all others).
int closestToAim(List<Offset?> centres, Rect aim) {
  var best = -1;
  var bestDistance = double.infinity;
  for (var i = 0; i < centres.length; i++) {
    final c = centres[i];
    final d = c == null ? double.maxFinite : (c - aim.center).distanceSquared;
    if (best < 0 || d < bestDistance) {
      best = i;
      bestDistance = d;
    }
  }
  return best;
}

enum DuplicateMode {
  /// The same value is accepted again only after it was out of frame for a while.
  afterLeavingFrame('after-leaving-frame'),

  /// A value is accepted once per batch.
  neverInBatch('never-in-batch'),

  /// The same value is accepted again after N seconds.
  cooldown('cooldown');

  const DuplicateMode(this.id);

  /// Stored in the settings.
  final String id;

  static DuplicateMode parse(String? s) =>
      values.firstWhere((m) => m.id == s, orElse: () => afterLeavingFrame);
}

/// Decides whether a code seen by the camera is a new scan or the same label still in
/// front of it. Only the code that won the aim window is asked about. Pure: the caller
/// gives the time.
class DuplicateGuard {
  DuplicateGuard({
    this.mode = DuplicateMode.afterLeavingFrame,
    this.cooldown = const Duration(seconds: 5),
    this.outOfFrame = const Duration(seconds: 1),
  });

  DuplicateMode mode;
  Duration cooldown;

  /// How long a code must have been absent to count as having left the frame.
  final Duration outOfFrame;

  final _lastSeen = <String, DateTime>{};
  final _acceptedAt = <String, DateTime>{};
  final _batch = <String>{};

  /// Codes whose scan was dropped: they count again only once they have left the frame.
  final _held = <String>{};
  String? _newInBatch;

  /// Codes already scanned in the current batch (after a restart).
  void primeBatch(Iterable<String> codes) {
    _batch
      ..clear()
      ..addAll(codes);
  }

  /// A new batch: `never-in-batch` forgets what it has seen.
  void newBatch() => _batch.clear();

  /// `true` if [code], seen at [now], is a new scan. Records the sighting either way.
  bool allow(String code, DateTime now) {
    final seen = _lastSeen[code];
    _lastSeen[code] = now;
    _lastSeen.removeWhere((_, t) => now.difference(t) > outOfFrame * 4);
    _acceptedAt.removeWhere((_, t) => now.difference(t) >= cooldown);
    if (_held.contains(code)) {
      if (seen != null && now.difference(seen) < outOfFrame) return false;
      _held.remove(code);
    }
    final ok = switch (mode) {
      DuplicateMode.afterLeavingFrame => seen == null || now.difference(seen) >= outOfFrame,
      DuplicateMode.neverInBatch => !_batch.contains(code),
      DuplicateMode.cooldown => !_acceptedAt.containsKey(code),
    };
    if (ok) {
      _acceptedAt[code] = now;
      _newInBatch = _batch.add(code) ? code : null;
    }
    return ok;
  }

  /// The scan of an accepted [code] was stored at [now], after time spent on its fields
  /// during which the camera was not asked: the label may well still be in front of it.
  void settle(String code, DateTime now) {
    _lastSeen[code] = now;
    _acceptedAt[code] = now;
    _batch.add(code);
  }

  /// The scan of an accepted [code] was dropped: it was never taken, so it can be scanned
  /// again, but not while it has not left the frame.
  void dismiss(String code, DateTime now) {
    _lastSeen[code] = now;
    _acceptedAt.remove(code);
    if (_newInBatch == code) _batch.remove(code);
    _held.add(code);
  }

  /// Whether a refusal deserves a hint to the user. In `after-leaving-frame` the same label
  /// stays in view for seconds, so a hint would only be noise.
  bool get explainsRefusals => mode != DuplicateMode.afterLeavingFrame;
}

// Fields (SPEC §8) ----------------------------------------------------------------------

/// Longest field value, in characters. The PC refuses a longer one.
const maxFieldChars = 256;

enum FieldError { required, number, choice, tooLong }

final _unseen = RegExp(r'[\u0000-\u001f\u007f-\u009f\u2028\u2029]');
final _number = RegExp(r'^-?[0-9]+([.,][0-9]+)?$');

/// Why [value] cannot be given to [field], or `null` when it can. It only guides the form:
/// the PC checks every value again before typing and is the one that decides.
FieldError? fieldError(PhoneField field, String value) {
  if (value.replaceAll(_unseen, '').trim().isEmpty) {
    return field.required ? FieldError.required : null;
  }
  if (value.runes.length > maxFieldChars) return FieldError.tooLong;
  return switch (field.type) {
    FieldType.number => _number.hasMatch(value.trim()) ? null : FieldError.number,
    FieldType.choice => field.options.contains(value) ? null : FieldError.choice,
    FieldType.text => null,
  };
}
