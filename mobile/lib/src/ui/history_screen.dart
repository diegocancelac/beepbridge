// The scan history (SPEC §11.1.7): batches and their scans, a filter, CSV export and clearing.

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import '../export.dart';
import '../history.dart';
import '../model.dart';
import '../scan_book.dart';
import 'texts.dart';

/// The scans of one batch of one PC, newest first.
typedef _Batch = ({String pcId, int number, List<ScanRecord> scans});

class HistoryScreen extends StatefulWidget {
  const HistoryScreen({super.key, required this.app});

  final AppState app;

  @override
  State<HistoryScreen> createState() => HistoryScreenState();
}

class HistoryScreenState extends State<HistoryScreen> {
  /// Changes this close together cause one reload.
  static const _reloadGroup = Duration(milliseconds: 300);

  /// The filter waits this long after the last key in the search field.
  static const _searchPause = Duration(milliseconds: 250);

  List<ScanRecord>? _scans;
  Map<String, int> _current = {};
  final _expanded = <(String, int)>{};
  final _search = TextEditingController();
  ScanState? _state;
  String? _pc;
  ScanBook? _book;
  bool _loading = false;
  Timer? _reload;
  Timer? _searching;

  /// What the list is filtered by: the search field once typing pauses.
  String _query = '';

  /// [Store.writeCount] when [_scans] was read.
  int? _readAt;

  /// The batches of [_scans], and what the filter in [_filteredFor] leaves of them.
  Map<(String, int), _Batch> _whole = {};
  List<_Batch> _shown = [];
  (List<ScanRecord>, String, ScanState?, String?)? _filteredFor;

  @visibleForTesting
  int reads = 0;

  @visibleForTesting
  int filterings = 0;

  AppState get app => widget.app;

  @override
  void initState() {
    super.initState();
    // States keep changing while the screen is open.
    _book = app.book?..addListener(_changed);
    _load();
  }

  @override
  void dispose() {
    _book?.removeListener(_changed);
    _reload?.cancel();
    _searching?.cancel();
    _search.dispose();
    super.dispose();
  }

  void _changed() => _reload ??= Timer(_reloadGroup, () {
        _reload = null;
        _load();
      });

  /// Reads the history again, unless nothing was written since the last time.
  Future<void> _load() async {
    if (_loading) return _changed();
    _loading = true;
    final writes = await app.store.writeCount();
    if (writes != _readAt) {
      final scans = await app.store.history();
      final current = await app.store.currentBatches();
      if (!mounted) return;
      reads++;
      _readAt = writes;
      setState(() {
        _scans = scans;
        _current = current;
      });
    }
    _loading = false;
  }

  String _pcName(String id) {
    for (final pc in app.pcs) {
      if (pc.id == id) return pc.displayName;
    }
    return '';
  }

  bool get _filtering => _query.isNotEmpty || _state != null || _pc != null;

  bool _matches(ScanRecord s) {
    if (_state != null && s.state != _state) return false;
    if (_pc != null && s.pcId != _pc) return false;
    return _query.isEmpty ||
        s.code.toLowerCase().contains(_query) ||
        s.fields.values.any((v) => v.toLowerCase().contains(_query));
  }

  void _filter(List<ScanRecord> scans) {
    // A list is equal only to itself: a new read filters again.
    final by = (scans, _query, _state, _pc);
    if (by == _filteredFor) return;
    _filteredFor = by;
    filterings++;
    _whole = {for (final b in _batches(scans)) (b.pcId, b.number): b};
    _shown = _filtering ? _batches(scans.where(_matches)) : _whole.values.toList();
  }

  /// Batches by their newest scan.
  List<_Batch> _batches(Iterable<ScanRecord> scans) {
    final by = <(String, int), List<ScanRecord>>{};
    for (final s in scans) {
      (by[(s.pcId, s.batch)] ??= []).add(s);
    }
    return [for (final e in by.entries) (pcId: e.key.$1, number: e.key.$2, scans: e.value)];
  }

  String _title(L l, _Batch b) => b.number == 0 ? l.earlierScans : l.batchTitle(b.number);

  String _date(DateTime t) => MaterialLocalizations.of(context).formatShortDate(t);

  String _day(DateTime t) => rfc3339Local(t).substring(0, 10);

  Future<void> _export(List<ScanRecord> scans, String name) async {
    final l = L.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final box = context.findRenderObject() as RenderBox?;
    final csv = historyCsv(
      scans,
      pcNames: {for (final pc in app.pcs) pc.id: pc.displayName},
      separator: app.settings.separatorFor(Localizations.localeOf(context).languageCode),
      guard: app.settings.csvGuard,
    );
    try {
      await app.exporter.export(
        name,
        csv,
        origin: box == null ? null : box.localToGlobal(Offset.zero) & box.size,
      );
    } catch (_) {
      messenger.showSnackBar(SnackBar(content: Text(l.exportFailed)));
    }
  }

  Future<void> _exportDates() async {
    final scans = _scans ?? const <ScanRecord>[];
    if (scans.isEmpty) return;
    final l = L.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final times = [for (final s in scans) s.capturedAt]..sort();
    final now = DateTime.now();
    final range = await showDateRangePicker(
      context: context,
      firstDate: DateUtils.dateOnly(times.first),
      lastDate: DateUtils.dateOnly(times.last.isAfter(now) ? times.last : now),
    );
    if (range == null || !mounted) return;
    final from = _day(range.start);
    final to = _day(range.end);
    final chosen = [
      for (final s in scans)
        if (_day(s.capturedAt) case final day when day.compareTo(from) >= 0 && day.compareTo(to) <= 0)
          s,
    ];
    if (chosen.isEmpty) {
      messenger.showSnackBar(SnackBar(content: Text(l.exportNothing)));
      return;
    }
    await _export(chosen, 'beepbridge_${from}_$to.csv');
  }

  Future<void> _delete({_Batch? batch}) async {
    final l = L.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final current = batch != null
        ? _current[batch.pcId] == batch.number
        : (_scans ?? const <ScanRecord>[]).any((s) => _current[s.pcId] == s.batch);
    final ok = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        content: SingleChildScrollView(
          child: Text([
            batch == null ? l.deleteAllConfirm : l.deleteBatchConfirm,
            l.deleteKeeps,
            if (current) l.deleteCurrentBatch,
          ].join('\n\n')),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx, false), child: Text(l.cancel)),
          FilledButton(onPressed: () => Navigator.pop(ctx, true), child: Text(l.delete)),
        ],
      ),
    );
    if (!(ok ?? false)) return;
    final Deletion done =
        await app.deleteHistory(pcId: batch?.pcId, batch: batch?.number);
    await _load();
    messenger.showSnackBar(SnackBar(
      content: Text([
        l.deletedSummary(done.deleted),
        if (done.kept > 0) l.keptSummary(done.kept),
      ].join('. ')),
    ));
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final scans = _scans;
    return Scaffold(
      appBar: AppBar(title: Text(l.history), actions: [
        IconButton(
          key: const ValueKey('export-dates'),
          tooltip: l.exportDates,
          icon: const Icon(Icons.ios_share),
          onPressed: scans == null || scans.isEmpty ? null : _exportDates,
        ),
        IconButton(
          key: const ValueKey('delete-all'),
          tooltip: l.deleteAll,
          icon: const Icon(Icons.delete_sweep),
          onPressed: scans == null || scans.isEmpty ? null : () => unawaited(_delete()),
        ),
      ]),
      body: scans == null
          ? const Center(child: CircularProgressIndicator())
          : scans.isEmpty
              ? Center(child: Text(l.historyEmpty))
              : Column(children: [_filters(l), Expanded(child: _list(l, scans))]),
    );
  }

  Widget _filters(L l) => Padding(
        padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
        child: Column(children: [
          TextField(
            controller: _search,
            decoration: InputDecoration(
              prefixIcon: const Icon(Icons.search),
              hintText: l.historySearch,
              isDense: true,
            ),
            onChanged: (_) {
              _searching?.cancel();
              _searching = Timer(_searchPause,
                  () => setState(() => _query = _search.text.trim().toLowerCase()));
            },
          ),
          Row(children: [
            Expanded(
              child: DropdownButton<ScanState?>(
                key: const ValueKey('state-filter'),
                isExpanded: true,
                value: _state,
                items: [
                  _choice(null, l.allStates),
                  for (final s in ScanState.values) _choice(s, stateText(l, s, online: true)),
                ],
                onChanged: (v) => setState(() => _state = v),
              ),
            ),
            if (app.pcs.length > 1) ...[
              const SizedBox(width: 16),
              Expanded(
                child: DropdownButton<String?>(
                  key: const ValueKey('pc-filter'),
                  isExpanded: true,
                  value: _pc,
                  items: [
                    _choice(null, l.allPcs),
                    for (final pc in app.pcs) _choice(pc.id, pc.displayName),
                  ],
                  onChanged: (v) => setState(() => _pc = v),
                ),
              ),
            ],
          ]),
        ]),
      );

  DropdownMenuItem<T> _choice<T>(T value, String text) => DropdownMenuItem(
        value: value,
        child: Text(text, maxLines: 1, overflow: TextOverflow.ellipsis),
      );

  Widget _list(L l, List<ScanRecord> scans) {
    _filter(scans);
    if (_shown.isEmpty) return Center(child: Text(l.historyNoMatch));
    // Headers and the scans of the open ones in one lazy list: a batch may hold thousands.
    final rows = <Object>[];
    for (final b in _shown) {
      final open = _filtering || _expanded.contains((b.pcId, b.number));
      rows.add((batch: b, open: open));
      if (open) rows.addAll(b.scans);
    }
    return ListView.builder(
      itemCount: rows.length,
      itemBuilder: (context, i) => switch (rows[i]) {
        final ScanRecord s => _scan(l, s),
        (batch: final _Batch b, open: final bool open) =>
          _header(l, b, _whole[(b.pcId, b.number)]!, open),
        _ => const SizedBox.shrink(),
      },
    );
  }

  /// [matching] is what the filter leaves of the batch; export and delete act on [all] of it.
  Widget _header(L l, _Batch matching, _Batch all, bool open) {
    final key = (all.pcId, all.number);
    return ListTile(
      key: ValueKey('batch-${all.pcId}-${all.number}'),
      leading: Icon(open ? Icons.expand_less : Icons.expand_more),
      title: Text('${_title(l, all)} · ${_pcName(all.pcId)}'),
      subtitle: Text([
        _date(all.scans.first.capturedAt),
        l.scanCount(matching.scans.length),
        if (_current[all.pcId] == all.number) l.currentBatch,
      ].join(' · ')),
      onTap: () => setState(() {
        if (!_expanded.remove(key)) _expanded.add(key);
      }),
      trailing: PopupMenuButton<String>(
        key: ValueKey('batch-menu-${all.pcId}-${all.number}'),
        onSelected: (v) => unawaited(v == 'export'
            ? _export(all.scans,
                'beepbridge_batch-${all.number}_${_day(all.scans.first.capturedAt)}.csv')
            : _delete(batch: all)),
        itemBuilder: (_) => [
          PopupMenuItem(value: 'export', child: Text(l.exportCsv)),
          PopupMenuItem(value: 'delete', child: Text(l.deleteBatch)),
        ],
      ),
    );
  }

  Widget _scan(L l, ScanRecord s) {
    final values = fieldSummary(s);
    final time = MaterialLocalizations.of(context)
        .formatTimeOfDay(TimeOfDay.fromDateTime(s.capturedAt));
    return ListTile(
      key: ValueKey('history-${s.pcId}-${s.seq}'),
      contentPadding: const EdgeInsets.only(left: 32, right: 16),
      leading: Icon(stateIcon(s.state, online: true)),
      title: Text(s.code, maxLines: 2, overflow: TextOverflow.ellipsis),
      subtitle: Text([
        '${_date(s.capturedAt)} $time · ${scanStateText(l, s, online: true)}',
        if (values.isNotEmpty) values,
      ].join('\n')),
    );
  }
}
