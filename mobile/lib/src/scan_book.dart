// Scans for one PC: capture, send decision, PC statuses, discard and feedback events.
// The connection feeds it; it never touches sockets itself, so it is tested directly.

import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:flutter/foundation.dart';

import 'model.dart';
import 'rules.dart';
import 'store.dart';

/// One feedback event for the UI and the sound/haptic player.
class FeedbackEvent {
  const FeedbackEvent(
    this.outcome, {
    this.scan,
    this.reason,
    this.pendingCount = 0,
    this.typedCount = 0,
  });

  final Outcome outcome;
  final ScanRecord? scan;
  final String? reason;

  /// Scans held by the phone for this PC after this event.
  final int pendingCount;

  /// For a [Outcome.sent] that sums up several scans (a finished release, or a `sync` that
  /// reported many): how many were typed. 0 for a single scan.
  final int typedCount;
}

/// Writes one scan to the live connection, as part of backlog release [release] if given.
/// Returns `false` when nothing could be written.
typedef ScanWriter = bool Function(ScanRecord scan, {String? release});

/// Asks the PC to give back every scan of a release that is not typed yet. Returns `false`
/// when nothing could be written.
typedef ReleaseCanceller = bool Function(String release);

/// When a code was read, on both clocks of the phone.
typedef ReadStamp = ({DateTime at, Duration mark});

/// Time since the app first asked, which no change of the phone's clock moves. On Android it
/// stands still while the phone is asleep, so it cannot tell an age by itself.
final Stopwatch _uptime = Stopwatch()..start();

/// Most scans one release carries (SPEC §6.6 rule 5).
const maxRelease = 200;

/// Unsent reasons that mean "the user (or a window change) stopped this one": the grace
/// window never sends them again by itself.
const heldReasons = {'release_cancelled', 'focus_changed'};

/// A backlog release this phone sent, from the first scan to the last status.
class ReleaseRun {
  ReleaseRun(this.id, this._monotonic) : startedAt = _monotonic();

  final String id;
  final Duration Function() _monotonic;

  /// On the monotonic clock, like [endsAt]: a release lasts no longer than its connection,
  /// which is closed when the app leaves the screen, so the phone cannot sleep in one.
  final Duration startedAt;
  final Set<int> seqs = {};

  /// When the PC will start typing, from its latest `countdown`. `null` until it answers.
  Duration? endsAt;

  /// Where the PC says the scans will go (a window title), if it knows.
  String? target;

  /// Scans of this release the PC reported typed so far.
  int typed = 0;

  /// "Cancel" was tapped: no further scan of this release leaves the phone.
  bool cancelled = false;

  int get count => seqs.length;

  Duration get left {
    final e = endsAt;
    if (e == null) return Duration.zero;
    final left = e - _monotonic();
    return left.isNegative ? Duration.zero : left;
  }

  bool get counting => left > Duration.zero;
}

/// A scan was about to be stored without a value for every field of its profile.
class FieldsIncomplete implements Exception {
  const FieldsIncomplete(this.fieldId);

  final String fieldId;

  @override
  String toString() => 'FieldsIncomplete($fieldId)';
}

/// Values by profile ID and field ID.
typedef _Values = Map<String, Map<String, String>>;

_Values _parseValues(Object? raw) {
  if (raw is! Map<String, dynamic>) return {};
  return {
    for (final e in raw.entries)
      if (e.value is Map<String, dynamic>)
        e.key: (e.value as Map<String, dynamic>).cast<String, String>(),
  };
}

String newReleaseId() {
  final r = Random.secure();
  return [for (var i = 0; i < 16; i++) r.nextInt(256).toRadixString(16).padLeft(2, '0')].join();
}

class ScanBook extends ChangeNotifier {
  ScanBook(
    this.store,
    this.pc, {
    DateTime Function()? clock,
    Duration Function()? monotonic,
    this.receivedTimeout = const Duration(seconds: 3),
    Duration Function()? graceWindow,
    String Function()? releaseId,
    this.onNewBatch,
  })  : _clock = clock ?? DateTime.now,
        _monotonic = monotonic ?? (() => _uptime.elapsed),
        _grace = graceWindow ?? (() => const Duration(seconds: 10)),
        _newReleaseId = releaseId ?? newReleaseId;

  final Store store;
  final PcRecord pc;
  final DateTime Function() _clock;
  final Duration Function() _monotonic;
  final Duration receivedTimeout;
  final Duration Function() _grace;
  final String Function() _newReleaseId;

  /// A batch ended: retention may now remove it.
  final Future<void> Function()? onNewBatch;

  final _historyDeleted = StreamController<void>.broadcast();
  final _feedback = StreamController<FeedbackEvent>.broadcast();
  final _profileGone = StreamController<String>.broadcast();
  final Map<int, Timer> _waitingReceived = {};
  final Map<String, ReleaseRun> _releases = {};
  final Map<int, String> _releaseOf = {};

  /// The monotonic mark of every scan read since this book was made. A scan without one is
  /// from before, and is never sent by itself.
  final Map<int, Duration> _readMark = {};
  Timer? _heldNotice;
  String? _heldReason;
  Future<void> _serial = Future.value();

  List<ScanRecord> recent = [];
  List<ScanRecord> open = [];

  /// Uncertain scans the user has not resent or marked yet.
  List<ScanRecord> uncertain = [];

  // Link facts, set by the connection.
  bool ready = false;
  String typing = 'unavailable';
  String? typingReason;
  int pcQueue = 0;
  List<String> warnings = const [];
  bool suspect = false;
  ScanWriter? _writer;
  ReleaseCanceller? _canceller;

  /// Changes whenever the connection does.
  int _connection = 0;

  Stream<FeedbackEvent> get feedback => _feedback.stream;

  /// Emits the name of the active profile when the PC removed it (or made it unusable) and the
  /// phone went back to the built-in one.
  Stream<String> get profileGone => _profileGone.stream;

  /// Emits after scans were deleted from the history, so that what was read from it (the
  /// codes of the batch) is read again.
  Stream<void> get historyDeleted => _historyDeleted.stream;

  /// Profile new scans are captured with (SPEC §8).
  PhoneProfile get profile => pc.effectiveProfile;

  int get unsentCount => open.where((s) => s.state == ScanState.unsent).length;

  /// Scans that may already have been typed (cannot be discarded).
  int get unconfirmedCount => sentUnconfirmedCount(open);

  bool get hasBacklog => open.any((s) => s.state == ScanState.unsent);

  /// Scans not typed yet that the phone is holding (both classes).
  int get pendingCount => open.length;

  List<int> get unconfirmed => unconfirmedSeqs(open);

  /// The scans only the phone holds, oldest first.
  List<ScanRecord> get backlog =>
      [for (final s in open) if (s.state == ScanState.unsent) s]..sort((a, b) => a.seq - b.seq);

  /// Scans written to the PC with no final status yet.
  List<ScanRecord> get inFlight => [for (final s in open) if (s.state.isSentUnconfirmed) s];

  /// Releases whose countdown is running, soonest first.
  List<ReleaseRun> get countingDown => [
        for (final r in _releases.values)
          if (r.counting) r,
      ]..sort((a, b) => a.endsAt!.compareTo(b.endsAt!));

  /// Whether the PC understands "cancel this release" (protocol 1.1).
  bool get canCancelRelease => _canceller != null;

  LinkView get view => LinkView(
        ready: ready && _writer != null,
        typing: typing,
        suspect: suspect,
        hasBacklog: hasBacklog,
      );

  /// Current batch of this PC (1, 2, …). It groups scans for the `never-in-batch` duplicate
  /// guard and is what the values of the batch fields live for.
  int batch = 1;

  _Values _batchValues = {};
  _Values _lastValues = {};

  Future<void> load() async {
    for (final p in pc.profiles) {
      _lastProfileNames[p.id] = p.name;
    }
    final settings = await store.readSettings();
    batch = int.tryParse(settings[Store.batchKey(pc.id)] ?? '') ?? 1;
    final batchJson = jsonDecode(settings[Store.batchValuesKey(pc.id)] ?? '{}') as Map;
    // Values of an earlier batch are never taken for this one.
    _batchValues = batchJson['batch'] == batch ? _parseValues(batchJson['values']) : {};
    _lastValues = _parseValues(jsonDecode(settings[Store.lastValuesKey(pc.id)] ?? '{}'));
    await _reload();
  }

  /// Runs [f] after everything queued before it: captures and sends that touch the same
  /// scans never overlap, so the order of `seq` is the order on the wire.
  Future<T> _locked<T>(Future<T> Function() f) {
    final run = _serial.then((_) => f());
    _serial = run.then<void>((_) {}, onError: (Object _) {});
    return run;
  }

  // Connection events --------------------------------------------------------------------

  /// `welcome` and `sync` processed: new scans can go live. Scans held from before are sent
  /// again by themselves only if every one is within the grace window (SPEC §6.6 rule 2).
  void linkReady(ScanWriter writer, {ReleaseCanceller? canceller}) {
    _connection++;
    _writer = writer;
    _canceller = canceller;
    ready = true;
    suspect = false;
    notifyListeners();
    unawaited(_applyGrace());
  }

  void linkState(String typing, String? reason, int queue, List<String> warnings) {
    final wasArmed = this.typing == 'armed';
    this.typing = typing;
    typingReason = reason;
    pcQueue = queue;
    this.warnings = warnings;
    notifyListeners();
    // The PC is typing again after a pause or an unavailable spell.
    if (ready && !wasArmed && typing == 'armed') unawaited(_applyGrace());
  }

  void linkLost() {
    _connection++;
    _writer = null;
    _canceller = null;
    ready = false;
    suspect = false;
    for (final t in _waitingReceived.values) {
      t.cancel();
    }
    _waitingReceived.clear();
    // The PC cancels a countdown when the phone drops; `sync` says what became of the scans.
    _releases.clear();
    _releaseOf.clear();
    notifyListeners();
  }

  /// An answer about [seqs] has arrived and waits to be processed. The PC answers a release
  /// one scan at a time and each answer takes a while to process, so neither wait is silence:
  /// these scans have their answer, and the others get the whole timeout again.
  void heard(Iterable<int> seqs) {
    var answered = false;
    for (final seq in seqs) {
      final timer = _waitingReceived.remove(seq);
      if (timer == null) continue;
      timer.cancel();
      answered = true;
    }
    if (!answered) return;
    for (final seq in _waitingReceived.keys.toList()) {
      _waitingReceived[seq]!.cancel();
      _awaitReceived(seq);
    }
  }

  void _awaitReceived(int seq) =>
      _waitingReceived[seq] = Timer(receivedTimeout, () => _noReceived(seq));

  /// Applies `ack` and `sync` items.
  Future<void> applyStatuses(List<(int, String, String?)> items) async {
    final outcomes = <(Outcome, ScanRecord)>[];
    final touched = <String>{};
    var typedInRelease = 0;
    for (final (seq, status, reason) in items) {
      if (status == 'received' || status == 'typing') {
        _waitingReceived.remove(seq)?.cancel();
        suspect = false;
      }
      final s = _find(seq) ?? await store.scan(pc.id, seq);
      if (s == null) continue;
      final t = applyStatus(s.state, status, reason);
      if (t == null) continue;
      if (t.state.isFinal || t.state == ScanState.unsent) {
        _waitingReceived.remove(seq)?.cancel();
      }
      s
        ..state = t.state
        ..reason = t.reason
        ..updatedAt = _clock();
      await store.updateScan(s);
      final rid = _releaseOf[seq];
      final run = rid == null ? null : _releases[rid];
      if (run != null) touched.add(run.id);
      if (t.outcome == Outcome.sent && run != null) {
        // One summary when the release ends, not one beep per scan.
        run.typed++;
        typedInRelease++;
      } else if (t.outcome == Outcome.pending && heldReasons.contains(t.reason)) {
        _noteHeld(t.reason!);
      } else if (t.outcome != null) {
        outcomes.add((t.outcome!, s));
      }
    }
    await _reload();
    // Many scans typed in one report (a `sync` after a reconnect): one beep, one summary.
    final sent = [for (final (o, _) in outcomes) if (o == Outcome.sent) o];
    var summarised = false;
    for (final (o, s) in outcomes) {
      if (o == Outcome.sent && sent.length > 1) {
        if (!summarised) {
          summarised = true;
          _emit(Outcome.sent, typedCount: sent.length);
        }
        continue;
      }
      _emit(o, scan: s, reason: s.reason);
    }
    if (typedInRelease > 0 || touched.isNotEmpty) _finishReleases(touched);
  }

  /// Scans handed back because a release was cancelled or the window changed give one
  /// notice for the lot, a moment after the first one arrives, with the count by then.
  void _noteHeld(String reason) {
    _heldReason ??= reason;
    _heldNotice ??= Timer(const Duration(milliseconds: 400), () {
      final r = _heldReason;
      _heldNotice = null;
      _heldReason = null;
      if (r != null) _emit(Outcome.pending, reason: r);
    });
  }

  void _finishReleases(Set<String> ids) {
    for (final id in ids) {
      final run = _releases[id];
      if (run == null) continue;
      final waiting = run.seqs.any((q) => _find(q)?.state.isSentUnconfirmed ?? false);
      if (waiting) continue;
      _releases.remove(id);
      for (final q in run.seqs) {
        _releaseOf.remove(q);
      }
      if (run.typed > 0) _emit(Outcome.sent, typedCount: run.typed);
    }
    notifyListeners();
  }

  /// The PC announced (or refreshed) the countdown of [release].
  void countdown(String release, int seconds, String? target) {
    final run = _releases[release];
    if (run == null) return;
    run
      ..endsAt = _monotonic() + Duration(seconds: seconds)
      ..target = target;
    notifyListeners();
  }

  /// Starts a new batch: `never-in-batch` scans everything again and the batch fields are
  /// asked again.
  Future<void> newBatch() async {
    batch++;
    _batchValues = {};
    await store.writeSetting(Store.batchKey(pc.id), '$batch');
    await _storeBatchValues();
    notifyListeners();
    await onNewBatch?.call();
  }

  // History ------------------------------------------------------------------------------

  /// Scans were deleted. With [forgetSuggestions] (the user cleared history), the values
  /// last given to the fields go too.
  Future<void> historyChanged({bool forgetSuggestions = false}) => _locked(() async {
        if (_disposed) return;
        if (forgetSuggestions) {
          _lastValues = {};
          await store.deleteSetting(Store.lastValuesKey(pc.id));
        }
        await _reload();
        if (!_historyDeleted.isClosed) _historyDeleted.add(null);
      });

  // Fields -------------------------------------------------------------------------------

  /// The profile with [id] as the PC offers it now, or `null`.
  PhoneProfile? profileById(String id) {
    for (final p in pc.profiles) {
      if (p.id == id) return p;
    }
    return null;
  }

  /// The values given to the batch fields of [of] in this batch. A value that no longer fits
  /// its field (the PC changed it) is left out, so it is asked again.
  Map<String, String> batchValues([PhoneProfile? of]) {
    final p = of ?? profile;
    final stored = _batchValues[p.id] ?? const {};
    return {
      for (final f in p.batchFields)
        if (stored[f.id] case final v? when fieldError(f, v) == null) f.id: v,
    };
  }

  /// Whether some batch field of the active profile has no value in this batch yet.
  bool get needsBatchValues => batchValues().length < profile.batchFields.length;

  /// Sets batch fields of the profile [of]. Scans already taken keep the values they have.
  Future<void> setBatchValues(PhoneProfile of, Map<String, String> values) async {
    (_batchValues[of.id] ??= {}).addAll(values);
    await _storeBatchValues();
    await _remember(of.id, values);
    notifyListeners();
  }

  /// The last value given to a field, to be suggested.
  String? lastValue(String profileId, String fieldId) => _lastValues[profileId]?[fieldId];

  Future<void> _storeBatchValues() => store.writeSetting(
        Store.batchValuesKey(pc.id),
        jsonEncode({'batch': batch, 'values': _batchValues}),
      );

  Future<void> _remember(String profileId, Map<String, String> values) async {
    final last = _lastValues[profileId] ??= {};
    last.addAll({for (final e in values.entries) if (e.value.isNotEmpty) e.key: e.value});
    await store.writeSetting(Store.lastValuesKey(pc.id), jsonEncode(_lastValues));
  }

  /// A code was read and its fields are about to be asked: the same "captured" feedback a
  /// scan without fields gives when it is stored.
  void announceRead() => _emit(Outcome.captured);

  /// Codes already scanned in the current batch.
  Future<Set<String>> batchCodes() => store.codesInBatch(pc.id, batch);

  /// The PC sent its profiles (`pc.profilesJson` is already updated). If the active one is
  /// gone, new scans go back to "Default" and the user is told once.
  Future<void> profilesUpdated() async {
    final wanted = pc.activeProfile;
    final usable = pc.profiles.any((p) => p.id == wanted && p.selectable);
    if (!usable && wanted != defaultProfileId) {
      final name = _lastProfileNames[wanted] ?? wanted;
      pc.activeProfile = defaultProfileId;
      await store.updatePcInfo(pc);
      if (!_profileGone.isClosed) _profileGone.add(name);
    }
    for (final p in pc.profiles) {
      _lastProfileNames[p.id] = p.name;
    }
    notifyListeners();
  }

  final Map<String, String> _lastProfileNames = {};

  /// Chooses the profile for new scans. Only profiles the PC offers and this app can use.
  Future<bool> selectProfile(String id) async {
    if (!pc.profiles.any((p) => p.id == id && p.selectable)) return false;
    pc.activeProfile = id;
    await store.updatePcInfo(pc);
    notifyListeners();
    return true;
  }

  // User actions -------------------------------------------------------------------------

  /// The stamp of a code read now.
  ReadStamp stamp() => (at: _clock(), mark: _monotonic());

  /// A code was read (or typed by hand). Stored with its `seq` first, then sent or kept.
  ///
  /// [each] holds the answers to the fields asked for this scan and [of] the profile they
  /// were asked for; the batch fields are taken from the current batch. Throws
  /// [FieldsIncomplete], storing nothing, unless every field has a value that fits it (an
  /// empty one for an optional field left blank). [read] is the stamp of when the code was
  /// read, if that was before the fields were filled in; [announce] is `false` if [announceRead] was called.
  Future<ScanRecord> capture(
    String code,
    String format, {
    Map<String, String> each = const {},
    PhoneProfile? of,
    ReadStamp? read,
    bool announce = true,
  }) {
    // Before waiting for its turn: the age counts from now.
    final taken = read ?? stamp();
    return _locked(() async {
      final p = of ?? profile;
      final batched = batchValues(p);
      final values = <String, String>{};
      for (final f in p.fields) {
        final v = f.mode == FieldMode.batch ? batched[f.id] : each[f.id];
        if (v == null || fieldError(f, v) != null) throw FieldsIncomplete(f.id);
        values[f.id] = v;
      }
      final s = await store.capture(
        pc.id,
        code,
        format,
        taken.at,
        profile: p.id,
        batch: batch,
        fields: values,
        profileName: p.name,
        labels: {for (final f in p.fields) f.id: f.label},
      );
      _readMark[s.seq] = taken.mark;
      if (announce) _emit(Outcome.captured, scan: s);
      if (each.isNotEmpty) await _remember(p.id, each);
      final reason = pendingReason(view, typingReason: typingReason);
      if (reason == null && _writer != null) {
        // While a countdown runs the PC types in order only if this scan joins it: a live
        // scan would be typed before the ones it counts down.
        final join = _joinable();
        join?.seqs.add(s.seq);
        await _dispatch(s, run: join);
        // The release it was about to join has just been cancelled.
        if ((join?.cancelled ?? false) && s.state == ScanState.unsent) {
          await _reload();
          _emit(Outcome.pending, scan: s, reason: s.reason);
          return s;
        }
      } else {
        s
          ..reason = reason
          ..updatedAt = _clock();
        await store.updateScan(s);
        await _reload();
        _emit(Outcome.pending, scan: s, reason: reason);
        return s;
      }
      await _reload();
      return s;
    });
  }

  /// The release a new scan should join: one whose countdown is still running, or that
  /// was sent a moment ago and has not been answered yet.
  ReleaseRun? _joinable() {
    final now = _monotonic();
    ReleaseRun? best;
    for (final r in _releases.values) {
      final open = r.endsAt == null ? now - r.startedAt < const Duration(seconds: 2) : r.counting;
      if (open && (best == null || r.startedAt > best.startedAt)) best = r;
    }
    return best;
  }

  /// Writes [s] to the PC, as part of [run] if given (a scan that joins its countdown).
  /// Persists `sent` before writing: once bytes may have left, the scan must never be
  /// discardable again until the PC says what happened.
  Future<bool> _dispatch(ScanRecord s, {ReleaseRun? run}) async {
    final writer = _writer;
    if (writer == null) return false;
    s
      ..state = ScanState.sent
      ..reason = null
      ..updatedAt = _clock();
    await store.updateScan(s);
    // "Cancel" may have been tapped, also while that was being stored. Nothing of this scan
    // has left the phone, and the PC, which forgets a cancelled release, would open a new
    // countdown for it. No `await` may come between this check and the write. It is held like
    // the ones the PC gives back: the grace window does not send it by itself.
    if (run != null && run.cancelled) {
      s
        ..state = ScanState.unsent
        ..reason = 'release_cancelled'
        ..updatedAt = _clock();
      await store.updateScan(s);
      return false;
    }
    if (run != null) _releaseOf[s.seq] = run.id;
    return _write(writer, s, release: run?.id);
  }

  /// Hands [s], already stored as `sent`, to [writer] and starts waiting for the PC.
  bool _write(ScanWriter writer, ScanRecord s, {String? release}) {
    final ok = writer(s, release: release);
    if (ok) {
      _awaitReceived(s.seq);
    } else {
      _emit(Outcome.pending, scan: s, reason: 'offline');
    }
    return ok;
  }

  /// Sends again, by themselves, the scans held while the link was down or the PC paused, if
  /// every one of them is younger than the grace window (SPEC §6.6 rule 2). Otherwise they
  /// stay as backlog until the user sends them.
  Future<void> _applyGrace() => _locked(() async {
        if (!ready || _writer == null || typing != 'armed' || suspect) return;
        final held = backlog;
        if (held.isEmpty) return;
        final grace = _grace();
        final brief = held.every((s) => _recent(s, grace) && !heldReasons.contains(s.reason));
        if (!brief) {
          notifyListeners();
          return;
        }
        for (final s in held) {
          if (!await _dispatch(s)) break;
        }
        await _reload();
      });

  /// Whether [s] was read less than [grace] ago. Both clocks have to say so: the phone's can
  /// be set back, which makes an old scan look new or not yet read, and the monotonic one
  /// stands still while the phone sleeps.
  bool _recent(ScanRecord s, Duration grace) {
    final mark = _readMark[s.seq];
    if (mark == null) return false;
    final age = _clock().difference(s.capturedAt);
    return !age.isNegative && age < grace && _monotonic() - mark < grace;
  }

  /// Why a release cannot start now, or `null` when it can.
  String? get sendBlockedReason {
    if (!ready || _writer == null) return 'offline';
    if (typing != 'armed') return typingReason ?? typing;
    if (suspect) return 'no_reply';
    return null;
  }

  /// "Send": releases the backlog (or the scans in [seqs]) to be typed after the PC's
  /// countdown, at most [maxRelease] of them, oldest first. Returns `null` when nothing was
  /// sent.
  Future<ReleaseRun?> release({Iterable<int>? seqs}) => _locked(() async {
        if (sendBlockedReason != null) return null;
        final wanted = seqs?.toSet();
        var list = [for (final s in backlog) if (wanted == null || wanted.contains(s.seq)) s];
        if (list.length > maxRelease) list = list.sublist(0, maxRelease);
        if (list.isEmpty) return null;
        final run = ReleaseRun(_newReleaseId(), _monotonic)..seqs.addAll(list.map((s) => s.seq));
        _releases[run.id] = run;
        final left = await _sendRelease(run, list);
        await _reload();
        return left ? run : null;
      });

  /// Stores all of [list] as `sent` in one transaction and then writes it with no `await` in
  /// between: a release saved one scan at a time could take longer than the PC's countdown,
  /// and what arrives after it opens another one (SPEC §6.6 rule 5). Whatever was not handed
  /// to the connection goes back to the backlog. `false` if that is all of it.
  Future<bool> _sendRelease(ReleaseRun run, List<ScanRecord> list) async {
    final writer = _writer!;
    final connection = _connection;
    final reasons = [for (final s in list) s.reason];
    final now = _clock();
    for (final s in list) {
      s
        ..state = ScanState.sent
        ..reason = null
        ..updatedAt = now;
    }
    await store.updateScans(list);
    // Nothing is written if the connection was lost or replaced while saving. The scan whose
    // write fails stays `sent`: some of it may have left.
    var handed = 0;
    if (connection == _connection) {
      for (final s in list) {
        _releaseOf[s.seq] = run.id;
        handed++;
        if (!_write(writer, s, release: run.id)) break;
      }
    }
    if (handed < list.length) {
      final back = list.sublist(handed);
      for (var i = handed; i < list.length; i++) {
        list[i]
          ..state = ScanState.unsent
          ..reason = reasons[i]
          ..updatedAt = _clock();
        run.seqs.remove(list[i].seq);
      }
      await store.updateScans(back);
    }
    if (handed > 0) return true;
    _releases.remove(run.id);
    _emit(Outcome.pending, reason: 'offline');
    return false;
  }

  /// Asks the PC to give back the scans of [run] that are not typed yet. They return to the
  /// backlog (as `deferred`) with the same `seq`. A scan captured from now on does not join it.
  bool cancelRelease(ReleaseRun run) {
    final asked = _canceller?.call(run.id) ?? false;
    if (asked) run.cancelled = true;
    return asked;
  }

  /// The uncertain scan [seq] while nobody has resent it or marked it as typed. To be read
  /// under [_locked], so that only one of the two can happen.
  Future<ScanRecord?> _unresolved(int seq) async {
    for (final s in await store.openUncertain(pc.id)) {
      if (s.seq == seq) return s;
    }
    return null;
  }

  /// "Resend" for an uncertain scan: a new scan with a new `seq` and the same code, in the
  /// backlog. The old one is never sent again (SPEC §6.5).
  Future<ScanRecord?> resend(int seq) => _locked(() async {
        final old = await _unresolved(seq);
        if (old == null) return null;
        final taken = stamp();
        final s = await store.capture(
          pc.id,
          old.code,
          old.format,
          taken.at,
          profile: old.profile,
          batch: batch,
          resentOf: seq,
          fields: old.fields,
          profileName: old.profileName,
          labels: old.labels,
        );
        _readMark[s.seq] = taken.mark;
        s
          ..reason = 'backlog'
          ..updatedAt = _clock();
        await store.updateScan(s);
        await _reload();
        return s;
      });

  /// "Mark as typed": the user checked the target and it is there.
  Future<bool> markTyped(int seq) => _locked(() async {
        final s = await _unresolved(seq);
        if (s == null) return false;
        s
          ..state = ScanState.typed
          ..reason = 'marked_typed'
          ..updatedAt = _clock();
        await store.updateScan(s);
        await _reload();
        return true;
      });

  void _noReceived(int seq) {
    _waitingReceived.remove(seq);
    // The silence of a release is one notice, not one per scan.
    final release = _releaseOf[seq];
    if (release != null) {
      _waitingReceived.removeWhere((other, timer) {
        if (_releaseOf[other] != release) return false;
        timer.cancel();
        return true;
      });
    }
    if (!ready) return;
    suspect = true;
    notifyListeners();
    _emit(Outcome.pending, scan: _find(seq), reason: 'no_reply');
  }

  /// Discards an unsent scan. Refused for sent-unconfirmed ones: the PC may have typed it.
  Future<bool> discard(int seq) => _locked(() => _discard(seq));

  /// Discards every scan that is unsent when its turn comes; nothing is sent in between. One
  /// transaction and one reload, so that new captures do not wait behind a long backlog.
  Future<int> discardAllUnsent() => _locked(() async {
        final held = {for (final s in open) s.seq};
        final gone = [
          for (final s in await store.openScans(pc.id))
            if (held.contains(s.seq) && s.state.canDiscard) s,
        ];
        if (gone.isEmpty) return 0;
        for (final s in gone) {
          s
            ..state = ScanState.discarded
            ..updatedAt = _clock();
        }
        await store.updateScans(gone);
        await _reload();
        return gone.length;
      });

  Future<bool> _discard(int seq) async {
    final s = await store.scan(pc.id, seq);
    if (s == null || !s.state.canDiscard) return false;
    s
      ..state = ScanState.discarded
      ..updatedAt = _clock();
    await store.updateScan(s);
    await _reload();
    return true;
  }

  ScanRecord? _find(int seq) {
    for (final s in open) {
      if (s.seq == seq) return s;
    }
    return null;
  }

  Future<void> _reload() async {
    open = await store.openScans(pc.id);
    recent = await store.recent(pc.id);
    uncertain = await store.openUncertain(pc.id);
    notifyListeners();
  }

  void _emit(Outcome o, {ScanRecord? scan, String? reason, int typedCount = 0}) {
    if (_feedback.isClosed) return;
    _feedback.add(FeedbackEvent(o,
        scan: scan, reason: reason, pendingCount: pendingCount, typedCount: typedCount));
  }

  bool _disposed = false;

  /// A late event of a closing connection must not trip over a disposed book.
  @override
  void notifyListeners() {
    if (!_disposed) super.notifyListeners();
  }

  @override
  void dispose() {
    _heldNotice?.cancel();
    linkLost();
    _feedback.close();
    _profileGone.close();
    _historyDeleted.close();
    _disposed = true;
    super.dispose();
  }
}
