// What may be deleted from the scan history (SPEC §9.4).

import 'model.dart';

/// What deciding needs to know about one scan of a PC.
class HistoryRef {
  const HistoryRef({
    required this.seq,
    required this.state,
    required this.batch,
    required this.capturedAt,
    this.resentOf,
  });

  final int seq;
  final ScanState state;
  final int batch;
  final DateTime capturedAt;
  final int? resentOf;
}

class Deletion {
  const Deletion({this.deleted = 0, this.kept = 0});

  final int deleted;

  /// Scans that were asked for and stay: still open, or part of a resend chain that does.
  final int kept;

  Deletion operator +(Deletion other) =>
      Deletion(deleted: deleted + other.deleted, kept: kept + other.kept);
}

/// The seqs of one PC that may be deleted when [wanted] picks what to delete.
///
/// A scan and everything resent from it form one chain, which goes whole or stays whole:
/// an `uncertain` scan counts as dealt with only while the scan that resent it exists, so
/// deleting that one alone would bring the original back to "Pending", and resending it from
/// there would type it twice. A chain goes only if every scan of it is wanted and settled:
/// not pending, not sent without confirmation, and not an `uncertain` nobody dealt with.
Set<int> deletableSeqs(List<HistoryRef> scans, bool Function(HistoryRef) wanted) {
  final bySeq = {for (final s in scans) s.seq: s};
  final resent = {for (final s in scans) ?s.resentOf};

  // The first scan of the chain; a resend always has a higher seq than its original.
  int root(HistoryRef s) {
    var at = s;
    while (true) {
      final before = bySeq[at.resentOf];
      if (before == null || before.seq >= at.seq) return at.seq;
      at = before;
    }
  }

  bool settled(HistoryRef s) =>
      s.state.isFinal && (s.state != ScanState.uncertain || resent.contains(s.seq));

  final chains = <int, List<HistoryRef>>{};
  for (final s in scans) {
    (chains[root(s)] ??= []).add(s);
  }
  return {
    for (final chain in chains.values)
      if (chain.every((s) => settled(s) && wanted(s)))
        for (final s in chain) s.seq,
  };
}
