// Scans for one PC: capture, send decision, PC statuses, discard and feedback events.
// The connection feeds it; it never touches sockets itself, so it is tested directly.

import 'dart:async';

import 'package:flutter/foundation.dart';

import 'model.dart';
import 'rules.dart';
import 'store.dart';

/// One feedback event for the UI and the sound/haptic player.
class FeedbackEvent {
  const FeedbackEvent(this.outcome, {this.scan, this.reason, this.pendingCount = 0});

  final Outcome outcome;
  final ScanRecord? scan;
  final String? reason;

  /// Scans held by the phone for this PC after this event.
  final int pendingCount;
}

/// Writes one scan to the live connection. Returns `false` when nothing could be written.
typedef ScanWriter = bool Function(ScanRecord scan);

class ScanBook extends ChangeNotifier {
  ScanBook(
    this.store,
    this.pc, {
    DateTime Function()? clock,
    this.receivedTimeout = const Duration(seconds: 3),
  }) : _clock = clock ?? DateTime.now;

  final Store store;
  final PcRecord pc;
  final DateTime Function() _clock;
  final Duration receivedTimeout;

  final _feedback = StreamController<FeedbackEvent>.broadcast();
  final _profileGone = StreamController<String>.broadcast();
  final Map<int, Timer> _waitingReceived = {};

  List<ScanRecord> recent = [];
  List<ScanRecord> open = [];

  // Link facts, set by the connection.
  bool ready = false;
  String typing = 'unavailable';
  String? typingReason;
  int pcQueue = 0;
  List<String> warnings = const [];
  bool suspect = false;
  ScanWriter? _writer;

  Stream<FeedbackEvent> get feedback => _feedback.stream;

  /// Emits the name of the active profile when the PC removed it (or made it unusable) and the
  /// phone went back to the built-in one.
  Stream<String> get profileGone => _profileGone.stream;

  /// Profile new scans are captured with (SPEC §8).
  PhoneProfile get profile => pc.effectiveProfile;

  int get unsentCount => open.where((s) => s.state == ScanState.unsent).length;

  /// Scans that may already have been typed (cannot be discarded).
  int get unconfirmedCount => sentUnconfirmedCount(open);

  bool get hasBacklog => open.any((s) => s.state == ScanState.unsent);

  /// Scans not typed yet that the phone is holding (both classes).
  int get pendingCount => open.length;

  List<int> get unconfirmed => unconfirmedSeqs(open);

  LinkView get view => LinkView(
        ready: ready && _writer != null,
        typing: typing,
        suspect: suspect,
        hasBacklog: hasBacklog,
      );

  /// Current batch of this PC (1, 2, …). A batch is only a counter in this phase: it groups
  /// scans for the `never-in-batch` duplicate guard; fields and export come later.
  int batch = 1;

  Future<void> load() async {
    for (final p in pc.profiles) {
      _lastProfileNames[p.id] = p.name;
    }
    final stored = (await store.readSettings())[Store.batchKey(pc.id)];
    batch = int.tryParse(stored ?? '') ?? 1;
    open = await store.openScans(pc.id);
    recent = await store.recent(pc.id);
    notifyListeners();
  }

  // Connection events --------------------------------------------------------------------

  /// `welcome` and `sync` processed: new scans can go live.
  void linkReady(ScanWriter writer) {
    _writer = writer;
    ready = true;
    suspect = false;
    notifyListeners();
  }

  void linkState(String typing, String? reason, int queue, List<String> warnings) {
    this.typing = typing;
    typingReason = reason;
    pcQueue = queue;
    this.warnings = warnings;
    notifyListeners();
  }

  void linkLost() {
    _writer = null;
    ready = false;
    suspect = false;
    for (final t in _waitingReceived.values) {
      t.cancel();
    }
    _waitingReceived.clear();
    notifyListeners();
  }

  /// Applies `ack` and `sync` items.
  Future<void> applyStatuses(List<(int, String, String?)> items) async {
    final outcomes = <(Outcome, ScanRecord)>[];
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
      if (t.outcome != null) outcomes.add((t.outcome!, s));
    }
    await _reload();
    for (final (o, s) in outcomes) {
      _emit(o, scan: s, reason: s.reason);
    }
  }

  /// Starts a new batch: `never-in-batch` scans everything again.
  Future<void> newBatch() async {
    batch++;
    await store.writeSetting(Store.batchKey(pc.id), '$batch');
    notifyListeners();
  }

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

  /// A code was read (or typed by hand). Stored with its `seq` first, then sent or kept.
  Future<ScanRecord> capture(String code, String format) async {
    final s = await store.capture(
      pc.id,
      code,
      format,
      _clock(),
      profile: profile.id,
      batch: batch,
    );
    _emit(Outcome.captured, scan: s);
    final reason = pendingReason(view, typingReason: typingReason);
    final writer = _writer;
    if (reason == null && writer != null) {
      // Persist `sent` before writing: once bytes may have left, the scan must never be
      // discardable again until the PC says what happened.
      s
        ..state = ScanState.sent
        ..updatedAt = _clock();
      await store.updateScan(s);
      final ok = writer(s);
      if (ok) {
        _waitingReceived[s.seq] = Timer(receivedTimeout, () => _noReceived(s.seq));
      } else {
        _emit(Outcome.pending, scan: s, reason: 'offline');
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
  }

  void _noReceived(int seq) {
    _waitingReceived.remove(seq);
    if (!ready) return;
    suspect = true;
    notifyListeners();
    _emit(Outcome.pending, scan: _find(seq), reason: 'no_reply');
  }

  /// Discards an unsent scan. Refused for sent-unconfirmed ones: the PC may have typed it.
  Future<bool> discard(int seq) async {
    final s = _find(seq);
    if (s == null || !s.state.canDiscard) return false;
    s
      ..state = ScanState.discarded
      ..updatedAt = _clock();
    await store.updateScan(s);
    await _reload();
    return true;
  }

  Future<int> discardAllUnsent() async {
    var n = 0;
    for (final s in [...open]) {
      if (await discard(s.seq)) n++;
    }
    return n;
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
    notifyListeners();
  }

  void _emit(Outcome o, {ScanRecord? scan, String? reason}) {
    if (_feedback.isClosed) return;
    _feedback.add(FeedbackEvent(o, scan: scan, reason: reason, pendingCount: pendingCount));
  }

  @override
  void dispose() {
    linkLost();
    _feedback.close();
    _profileGone.close();
    super.dispose();
  }
}
