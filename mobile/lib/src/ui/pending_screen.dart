// Pending scans of the active PC (SPEC §11.1.6): what the phone holds, what waits for the
// PC's answer, and what the PC could not vouch for.

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../model.dart';
import '../scan_book.dart';
import 'banner.dart';
import 'texts.dart';

/// "5 s ago", "3 min ago", "2 h ago".
String ageText(L l, DateTime at, DateTime now) {
  final d = now.difference(at);
  if (d.inSeconds < 60) return l.ageSeconds(d.inSeconds < 0 ? 0 : d.inSeconds);
  if (d.inMinutes < 60) return l.ageMinutes(d.inMinutes);
  return l.ageHours(d.inHours);
}

/// How long after things move the screen takes no taps on them: the second tap of a double
/// tap would act on whatever took their place.
const _settleTime = Duration(milliseconds: 500);

class PendingScreen extends StatefulWidget {
  const PendingScreen({super.key, required this.book});

  final ScanBook book;

  @override
  State<PendingScreen> createState() => _PendingScreenState();
}

class _PendingScreenState extends State<PendingScreen> {
  final _selected = <int>{};

  ScanBook get book => widget.book;

  /// An action of this screen is not over yet: a long send takes a while.
  bool _running = false;

  /// The pauses of the two parts of the screen. The countdown banners have their own, which
  /// does not wait for a send to end: "Cancel" is needed while it goes on.
  Timer? _rowsPause, _bannersPause;

  bool get _rowsHeld => _running || _rowsPause != null;
  bool get _bannersHeld => _bannersPause != null;

  @override
  void dispose() {
    _rowsPause?.cancel();
    _bannersPause?.cancel();
    super.dispose();
  }

  void _pauseRows() {
    _rowsPause?.cancel();
    _rowsPause = Timer(_settleTime, () => setState(() => _rowsPause = null));
  }

  void _pauseBanners() {
    _bannersPause?.cancel();
    _bannersPause = Timer(_settleTime, () => setState(() => _bannersPause = null));
  }

  /// Runs [action], which moves things on the screen, unless another one just did.
  Future<void> _once(Future<void> Function() action) async {
    if (_rowsHeld) return;
    setState(() {
      _running = true;
      _pauseBanners();
    });
    try {
      await action();
    } finally {
      if (mounted) {
        setState(() {
          _running = false;
          _pauseRows();
        });
      }
    }
  }

  Future<void> _send(Iterable<int>? seqs) async {
    final l = L.of(context);
    final blocked = book.sendBlockedReason;
    if (blocked != null) {
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(l.cannotSend(reasonText(l, blocked)))));
      return;
    }
    await _once(() async {
      setState(_selected.clear);
      await book.release(seqs: seqs);
    });
  }

  Future<void> _discardAll() async {
    final l = L.of(context);
    final n = book.unsentCount;
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        content: Text(l.discardConfirm(n)),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(l.cancel)),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(l.discard)),
        ],
      ),
    );
    if (ok ?? false) {
      await _once(() async {
        setState(_selected.clear);
        await book.discardAllUnsent();
      });
    }
  }

  Future<void> _resend(ScanRecord s) => _once(() async {
        final fresh = await book.resend(s.seq);
        if (fresh == null) return;
        // Resending is an explicit "type this": it goes out as a release, with the countdown.
        if (book.sendBlockedReason == null) await book.release(seqs: [fresh.seq]);
      });

  /// The banner tells the PC itself; here only the screen has to wait for what moves.
  void _cancelled() => setState(() {
        _pauseRows();
        _pauseBanners();
      });

  /// The line under a code, with the field values that will be typed with it.
  Widget _details(ScanRecord s, List<String> parts) {
    final values = fieldSummary(s);
    return Text([parts.join(' · '), if (values.isNotEmpty) values].join('\n'));
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    return Scaffold(
      appBar: AppBar(title: Text(l.pendingTitle)),
      body: ListenableBuilder(
        listenable: book,
        builder: (context, _) {
          final backlog = book.backlog;
          _selected.removeWhere((q) => !backlog.any((s) => s.seq == q));
          final inFlight = book.inFlight;
          final uncertain = book.uncertain;
          final now = DateTime.now();
          final empty = backlog.isEmpty && inFlight.isEmpty && uncertain.isEmpty;
          final rows = Column(children: [
            Expanded(
              child: ListView(children: [
                if (backlog.isNotEmpty) ...[
                  _Header(l.sectionBacklog(backlog.length), help: l.backlogHelp),
                  for (final s in backlog)
                    CheckboxListTile(
                      key: ValueKey('pending-${s.seq}'),
                      value: _selected.contains(s.seq),
                      onChanged: (on) => setState(
                          () => (on ?? false) ? _selected.add(s.seq) : _selected.remove(s.seq)),
                      secondary: Icon(stateIcon(s.state, online: true)),
                      title: Text(s.code, maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: _details(s, [
                        ageText(l, s.capturedAt, now),
                        if (s.reason != null) reasonText(l, s.reason),
                      ]),
                    ),
                ],
                if (inFlight.isNotEmpty) ...[
                  _Header(l.sectionInFlight(inFlight.length), help: l.cannotDiscard),
                  for (final s in inFlight)
                    ListTile(
                      key: ValueKey('pending-${s.seq}'),
                      leading: Icon(stateIcon(s.state, online: book.ready)),
                      title: Text(s.code, maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: _details(s, [
                        stateText(l, s.state, online: book.ready),
                        ageText(l, s.capturedAt, now),
                      ]),
                    ),
                ],
                if (uncertain.isNotEmpty) ...[
                  _Header(l.sectionUncertain(uncertain.length), help: l.uncertainHelp),
                  for (final s in uncertain)
                    ListTile(
                      key: ValueKey('pending-${s.seq}'),
                      leading: Icon(stateIcon(s.state, online: true)),
                      title: Text(s.code, maxLines: 1, overflow: TextOverflow.ellipsis),
                      subtitle: _details(s, [
                        ageText(l, s.capturedAt, now),
                        if (s.partlyTyped)
                          '${l.statePartlyTyped}. ${l.partlyTypedWarning}'
                        else if (s.reason != null)
                          reasonText(l, s.reason),
                      ]),
                      trailing: Wrap(spacing: 4, children: [
                        TextButton(
                          key: ValueKey('resend-${s.seq}'),
                          onPressed: () => _resend(s),
                          child: Text(l.resend),
                        ),
                        TextButton(
                          key: ValueKey('mark-${s.seq}'),
                          onPressed: () => _once(() => book.markTyped(s.seq)),
                          child: Text(l.markTyped),
                        ),
                      ]),
                    ),
                ],
              ]),
            ),
            if (backlog.isNotEmpty)
              SafeArea(
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Wrap(spacing: 8, runSpacing: 8, alignment: WrapAlignment.end, children: [
                    OutlinedButton.icon(
                      icon: const Icon(Icons.delete),
                      label: Text(l.discardAll),
                      onPressed: _discardAll,
                    ),
                    FilledButton.icon(
                      icon: const Icon(Icons.send),
                      label: Text(_selected.isEmpty
                          ? l.sendAll
                          : l.sendSelected(_selected.length)),
                      onPressed: () => _send(_selected.isEmpty ? null : _selected.toList()),
                    ),
                  ]),
                ),
              ),
          ]);
          return Column(children: [
            AbsorbPointer(
              absorbing: _bannersHeld,
              child: CountdownBanners(book: book, onCancel: _cancelled),
            ),
            Expanded(
              child: AbsorbPointer(
                absorbing: _rowsHeld,
                child: empty ? Center(child: Text(l.pendingEmpty)) : rows,
              ),
            ),
          ]);
        },
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header(this.title, {required this.help});

  final String title;
  final String help;

  @override
  Widget build(BuildContext context) {
    final t = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 16, 16, 4),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Text(title, style: t.titleSmall),
        const SizedBox(height: 2),
        Text(help, style: t.bodySmall),
      ]),
    );
  }
}
