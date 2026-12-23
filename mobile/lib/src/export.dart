// CSV export of the scan history (SPEC §10.2, §10.3), handed to the system share sheet.
//
// The file holds scanned codes, so it lives in the cache directory and only as long as the
// app receiving it may need it.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Rect;

import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

import 'model.dart';

/// How long after sharing the receiving app gets to read the file.
const exportLifetime = Duration(minutes: 10);

/// RFC 3339 in local time with its offset: `2026-12-22T10:20:30.123+01:00`.
String rfc3339Local(DateTime time) {
  final t = time.toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  final offset = t.timeZoneOffset.inMinutes;
  final sign = offset < 0 ? '-' : '+';
  final ms = t.millisecond.toString().padLeft(3, '0');
  return '${t.year.toString().padLeft(4, '0')}-${two(t.month)}-${two(t.day)}'
      'T${two(t.hour)}:${two(t.minute)}:${two(t.second)}.$ms'
      '$sign${two(offset.abs() ~/ 60)}:${two(offset.abs() % 60)}';
}

/// The first characters that make a spreadsheet read a value as a formula, or may: the
/// full-width signs ＝ ＋ － ＠ are included as a precaution. The PC's log has the same list.
final _formulaStart = RegExp(r'[=+\-@\t\r\n\uFF1D\uFF0B\uFF0D\uFF20]');

/// One RFC 4180 record, ended by CRLF. With [guard], a value a spreadsheet would read as a
/// formula gets a leading `'`. Same rules as the PC's scan log.
String csvRecord(List<String> values, String separator, {required bool guard}) {
  String field(String v) {
    if (guard && v.startsWith(_formulaStart)) v = "'$v";
    // Whichever separator the file uses, a spreadsheet must not split a value.
    if (!v.contains(RegExp('[,;\t"\r\n]'))) return v;
    return '"${v.replaceAll('"', '""')}"';
  }

  return '${values.map(field).join(separator)}\r\n';
}

/// The export of [scans], oldest first, in every state. One column per field label, union
/// across profiles; a label a profile uses twice gets two columns.
String historyCsv(
  List<ScanRecord> scans, {
  required Map<String, String> pcNames,
  required String separator,
  required bool guard,
}) {
  final ordered = [...scans]..sort((a, b) {
      final byTime = a.capturedAt.compareTo(b.capturedAt);
      return byTime != 0 ? byTime : a.seq.compareTo(b.seq);
    });
  // (label, how many times this scan used it before) → value.
  Map<(String, int), String> cells(ScanRecord s) {
    final used = <String, int>{};
    final out = <(String, int), String>{};
    for (final id in {...s.labels.keys.where(s.fields.containsKey), ...s.fields.keys}) {
      final label = s.labels[id] ?? id;
      final n = used[label] ?? 0;
      used[label] = n + 1;
      out[(label, n)] = s.fields[id]!;
    }
    return out;
  }

  final rows = [for (final s in ordered) (s, cells(s))];
  final columns = <(String, int)>{for (final (_, c) in rows) ...c.keys}.toList();
  final out = StringBuffer(csvRecord(
    ['scanned_at', 'code', 'format', 'pc', 'profile', 'status', 'batch', for (final (l, _) in columns) l],
    separator,
    guard: guard,
  ));
  for (final (s, c) in rows) {
    out.write(csvRecord(
      [
        rfc3339Local(s.capturedAt),
        s.code,
        s.format,
        pcNames[s.pcId] ?? '',
        s.profileName,
        s.state.name,
        '${s.batch}',
        for (final column in columns) c[column] ?? '',
      ],
      separator,
      guard: guard,
    ));
  }
  return out.toString();
}

/// Shares a file; `true` if the user closed the sheet without picking anything.
typedef ShareFile = Future<bool> Function(String path, Rect? origin);

Future<bool> _shareWithSheet(String path, Rect? origin) async {
  final result = await SharePlus.instance.share(ShareParams(
    files: [XFile(path, mimeType: 'text/csv')],
    // Where the sheet points on an iPad.
    sharePositionOrigin: origin,
  ));
  return result.status == ShareResultStatus.dismissed;
}

class Exporter {
  Exporter({Future<Directory> Function()? cacheDirectory, ShareFile? share})
      : _cache = cacheDirectory ?? getTemporaryDirectory,
        _share = share ?? _shareWithSheet;

  final Future<Directory> Function() _cache;
  final ShareFile _share;
  Timer? _expiry;

  /// Writes [csv] with a byte order mark as [name] and opens the share sheet.
  Future<void> export(String name, String csv, {Rect? origin}) async {
    // The expiry of the export before would delete this one early.
    _expiry?.cancel();
    await clear();
    final dir = Directory(p.join((await _cache()).path, 'export'));
    await dir.create(recursive: true);
    final file = File(p.join(dir.path, name));
    await file.writeAsBytes([0xEF, 0xBB, 0xBF, ...utf8.encode(csv)], flush: true);
    var dismissed = false;
    try {
      dismissed = await _share(file.path, origin);
    } catch (_) {
      await clear();
      rethrow;
    }
    if (dismissed) {
      await clear();
    } else {
      _expiry = Timer(exportLifetime, () => unawaited(clear()));
    }
  }

  /// Deletes exported files, or only those older than [olderThan]. Never throws: it also
  /// runs at start and when the app comes back.
  Future<void> clear({Duration olderThan = Duration.zero}) async {
    try {
      final cache = (await _cache()).path;
      final limit = DateTime.now().subtract(olderThan);
      // `share_plus` is where Android's share sheet keeps its own copy.
      for (final name in ['export', 'share_plus']) {
        final dir = Directory(p.join(cache, name));
        if (!await dir.exists()) continue;
        await for (final f in dir.list()) {
          if (olderThan == Duration.zero || (await f.stat()).modified.isBefore(limit)) {
            await f.delete(recursive: true);
          }
        }
      }
    } catch (_) {
      // No cache directory, or a file already gone: nothing to do.
    }
  }

  void dispose() => _expiry?.cancel();
}
