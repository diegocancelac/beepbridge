// Main screen: camera with aim frame, connection state, banners and the last scans.

import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import '../../l10n/app_localizations.dart';
import '../app_state.dart';
import '../connection.dart';
import '../model.dart';
import '../rules.dart';
import '../scan_book.dart';
import 'pc_detail_screen.dart';
import 'pcs_screen.dart';
import 'settings_screen.dart';
import 'texts.dart';
import 'theme.dart';

const scanFormats = [
  BarcodeFormat.qrCode,
  BarcodeFormat.ean13,
  BarcodeFormat.ean8,
  BarcodeFormat.upcA,
  BarcodeFormat.upcE,
  BarcodeFormat.code128,
  BarcodeFormat.code39,
  BarcodeFormat.itf14,
  BarcodeFormat.dataMatrix,
];

String formatName(BarcodeFormat f) => switch (f) {
      BarcodeFormat.qrCode => 'qr',
      BarcodeFormat.ean13 => 'ean13',
      BarcodeFormat.ean8 => 'ean8',
      BarcodeFormat.upcA => 'upca',
      BarcodeFormat.upcE => 'upce',
      BarcodeFormat.code128 => 'code128',
      BarcodeFormat.code39 => 'code39',
      BarcodeFormat.itf14 => 'itf',
      BarcodeFormat.dataMatrix => 'datamatrix',
      _ => f.name.toLowerCase(),
    };

class ScannerScreen extends StatefulWidget {
  const ScannerScreen({super.key, required this.app, this.camera = true});

  final AppState app;

  /// Widget tests run without a camera.
  final bool camera;

  @override
  State<ScannerScreen> createState() => _ScannerScreenState();
}

class _ScannerScreenState extends State<ScannerScreen> {
  MobileScannerController? _camera;
  StreamSubscription<FeedbackEvent>? _feedbackSub;
  StreamSubscription<String>? _goneSub;
  ScanBook? _book;
  bool _paused = false;
  bool _flash = false;

  AppState get app => widget.app;

  @override
  void initState() {
    super.initState();
    if (widget.camera) {
      _camera = MobileScannerController(
        formats: scanFormats,
        detectionSpeed: DetectionSpeed.noDuplicates,
      );
    }
    app.addListener(_bindBook);
    _bindBook();
    app.scannerVisible(true);
  }

  void _bindBook() {
    if (identical(_book, app.book)) return;
    _feedbackSub?.cancel();
    _goneSub?.cancel();
    _book = app.book;
    _feedbackSub = _book?.feedback.listen(_onFeedback);
    _goneSub = _book?.profileGone.listen(_onProfileGone);
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    app.removeListener(_bindBook);
    app.scannerVisible(false);
    _feedbackSub?.cancel();
    _goneSub?.cancel();
    _camera?.dispose();
    super.dispose();
  }

  void _onProfileGone(String name) {
    if (!mounted) return;
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(L.of(context).profileGoneNotice(name))));
  }

  void _onFeedback(FeedbackEvent e) {
    unawaited(app.player.play(e.outcome));
    if (!mounted) return;
    final l = L.of(context);
    final messenger = ScaffoldMessenger.of(context);
    switch (e.outcome) {
      case Outcome.captured:
        setState(() => _flash = true);
        Timer(const Duration(milliseconds: 180), () {
          if (mounted) setState(() => _flash = false);
        });
      case Outcome.sent:
        break;
      case Outcome.pending:
        // Consecutive pending notices merge: the new one replaces the old, with the count.
        messenger.hideCurrentSnackBar();
        final text = e.reason == 'no_reply'
            ? l.noReplyNotice(e.pendingCount)
            : l.pendingNotice(reasonText(l, e.reason), e.pendingCount);
        messenger.showSnackBar(SnackBar(
          backgroundColor: Attention.pendingBg,
          content: Row(children: [
            const Icon(Icons.schedule, color: Attention.pendingFg),
            const SizedBox(width: 12),
            Expanded(child: Text(text, style: const TextStyle(color: Attention.pendingFg))),
          ]),
          duration: const Duration(seconds: 4),
        ));
      case Outcome.failed:
        messenger.hideCurrentSnackBar();
        final s = e.scan;
        final text = s?.state == ScanState.uncertain
            ? l.uncertainNotice(reasonText(l, e.reason))
            : l.failedNotice(reasonText(l, e.reason));
        messenger.showSnackBar(SnackBar(
          backgroundColor: Attention.failedBg(context),
          content: Row(children: [
            Icon(Icons.error, color: Attention.failedFg(context)),
            const SizedBox(width: 12),
            Expanded(child: Text(text, style: TextStyle(color: Attention.failedFg(context)))),
          ]),
          // Persistent until dismissed (SPEC §9.2).
          duration: const Duration(days: 1),
          action: SnackBarAction(
            label: l.dismiss,
            textColor: Attention.failedFg(context),
            onPressed: messenger.hideCurrentSnackBar,
          ),
        ));
    }
  }

  Future<void> _onDetect(BarcodeCapture capture) async {
    if (_paused || _book == null) return;
    final b = capture.barcodes.firstOrNull;
    if (b == null) return;
    final value = b.rawValue;
    if (value == null || value.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(L.of(context).binaryRejected)));
      return;
    }
    // Single mode: one scan, show the result, the camera pauses until tapped.
    setState(() => _paused = true);
    await _camera?.pause();
    await _book!.capture(value, formatName(b.format));
  }

  Future<void> _resume() async {
    if (!_paused) return;
    setState(() => _paused = false);
    await _camera?.start();
  }

  Future<void> _manualEntry() async {
    final l = L.of(context);
    final ctrl = TextEditingController();
    final code = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(l.manualEntry),
        content: TextField(
          controller: ctrl,
          autofocus: true,
          decoration: InputDecoration(labelText: l.manualEntryHint),
          onSubmitted: (v) => Navigator.pop(ctx, v),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: Text(l.cancel)),
          FilledButton(onPressed: () => Navigator.pop(ctx, ctrl.text), child: Text(l.send)),
        ],
      ),
    );
    if (code != null && code.trim().isNotEmpty && _book != null) {
      await _book!.capture(code.trim(), 'manual');
    }
  }

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    final book = _book;
    final conn = app.connection;
    if (book == null || conn == null) return PcsScreen(app: app);
    return ListenableBuilder(
      listenable: Listenable.merge([book, conn]),
      builder: (context, _) {
        final online = conn.status == LinkStatus.online;
        return Scaffold(
          appBar: AppBar(
            title: InkWell(
              onTap: () => Navigator.push(context,
                  MaterialPageRoute<void>(builder: (_) => PcDetailScreen(app: app, pc: book.pc))),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text(book.pc.displayName, overflow: TextOverflow.ellipsis),
                Row(children: [
                  Icon(linkIcon(conn.status), size: 14),
                  const SizedBox(width: 4),
                  Flexible(
                    child: Text('${linkText(l, conn.status)} · ${book.profile.name}',
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.labelSmall),
                  ),
                ]),
              ]),
            ),
            actions: [
              if (book.pendingCount > 0)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 4),
                  child: Chip(
                    avatar: const Icon(Icons.schedule, size: 16, color: Attention.pendingFg),
                    backgroundColor: Attention.pendingBg,
                    label: Text(l.pendingBadge(book.pendingCount),
                        style: const TextStyle(color: Attention.pendingFg)),
                  ),
                ),
              if (_camera != null)
                IconButton(
                  tooltip: l.torch,
                  icon: const Icon(Icons.flashlight_on),
                  onPressed: () => _camera!.toggleTorch(),
                ),
              IconButton(
                tooltip: l.pcsTitle,
                icon: const Icon(Icons.computer),
                onPressed: () => Navigator.push(
                    context, MaterialPageRoute<void>(builder: (_) => PcsScreen(app: app))),
              ),
              IconButton(
                tooltip: l.settingsTitle,
                icon: const Icon(Icons.settings),
                onPressed: () => Navigator.push(context,
                    MaterialPageRoute<void>(builder: (_) => SettingsScreen(app: app))),
              ),
            ],
          ),
          floatingActionButton: FloatingActionButton.extended(
            onPressed: _manualEntry,
            icon: const Icon(Icons.keyboard),
            label: Text(l.manualEntry),
          ),
          body: Column(children: [
            if (_camera != null) _cameraView(l),
            ..._banners(l, book, conn),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
              child: Align(
                alignment: Alignment.centerLeft,
                child: Text(l.lastScans, style: Theme.of(context).textTheme.titleSmall),
              ),
            ),
            Expanded(child: ScanList(book: book, online: online)),
          ]),
        );
      },
    );
  }

  Widget _cameraView(L l) {
    return SizedBox(
      height: 240,
      child: GestureDetector(
        onTap: _resume,
        child: Stack(fit: StackFit.expand, children: [
          MobileScanner(
            controller: _camera,
            onDetect: _onDetect,
            errorBuilder: (context, error) => Container(
              color: Colors.black,
              padding: const EdgeInsets.all(16),
              alignment: Alignment.center,
              child: Text(
                error.errorCode == MobileScannerErrorCode.permissionDenied
                    ? l.cameraDenied
                    : error.errorCode.name,
                style: const TextStyle(color: Colors.white),
                textAlign: TextAlign.center,
              ),
            ),
          ),
          // Aim window.
          Center(
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 120),
              width: 240,
              height: 140,
              decoration: BoxDecoration(
                border: Border.all(color: _flash ? amber : Colors.white, width: _flash ? 5 : 2),
                borderRadius: BorderRadius.circular(12),
              ),
            ),
          ),
          if (_paused)
            Container(
              color: Colors.black54,
              alignment: Alignment.center,
              child: const Icon(Icons.play_circle, color: Colors.white, size: 56),
            ),
        ]),
      ),
    );
  }

  List<Widget> _banners(L l, ScanBook book, Connection conn) {
    final out = <Widget>[];
    if (conn.status == LinkStatus.unpaired || conn.lastError == 'not_the_pc' || conn.lastError == 'version') {
      final text = switch (conn.lastError) {
        'not_the_pc' => l.errorNotThePc,
        'version' => l.errorVersion,
        _ => l.errorNotPaired,
      };
      out.add(_Banner(icon: Icons.error, text: text, error: true));
    }
    if (book.ready && book.typing == 'paused') {
      out.add(_Banner(icon: Icons.pause_circle, text: l.pcPaused));
    } else if (book.ready && book.typing == 'unavailable') {
      out.add(_Banner(
          icon: Icons.keyboard_hide, text: l.pcUnavailable(reasonText(l, book.typingReason))));
    }
    if (book.warnings.contains('scan_log_failing')) {
      out.add(_Banner(icon: Icons.warning, text: l.warningScanLog));
    }
    if (book.unsentCount > 0) {
      out.add(_Banner(
        icon: Icons.schedule,
        text: l.backlogBanner(book.unsentCount, book.pc.displayName),
        action: TextButton(
          onPressed: () => _confirmDiscard(book),
          child: Text(l.discardAll, style: const TextStyle(color: Attention.pendingFg)),
        ),
      ));
    }
    if (book.unconfirmedCount > 0 && conn.status != LinkStatus.online) {
      out.add(_Banner(icon: Icons.sync_problem, text: l.unconfirmedBanner(book.unconfirmedCount)));
    }
    return out;
  }

  Future<void> _confirmDiscard(ScanBook book) async {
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
    if (ok ?? false) await book.discardAllUnsent();
  }
}

class _Banner extends StatelessWidget {
  const _Banner({required this.icon, required this.text, this.action, this.error = false});

  final IconData icon;
  final String text;
  final Widget? action;
  final bool error;

  @override
  Widget build(BuildContext context) {
    final bg = error ? Attention.failedBg(context) : Attention.pendingBg;
    final fg = error ? Attention.failedFg(context) : Attention.pendingFg;
    return Material(
      color: bg,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
        child: Row(children: [
          Icon(icon, color: fg),
          const SizedBox(width: 12),
          Expanded(child: Text(text, style: TextStyle(color: fg))),
          ?action,
        ]),
      ),
    );
  }
}

/// Last scans with state icon, code, time and reason.
class ScanList extends StatelessWidget {
  const ScanList({super.key, required this.book, required this.online});

  final ScanBook book;
  final bool online;

  @override
  Widget build(BuildContext context) {
    final l = L.of(context);
    if (book.recent.isEmpty) {
      return Center(
        child: Padding(padding: const EdgeInsets.all(24), child: Text(l.noScans)),
      );
    }
    final time = MaterialLocalizations.of(context);
    return ListView.builder(
      itemCount: book.recent.length,
      itemBuilder: (context, i) {
        final s = book.recent[i];
        final reason = s.reason == null ? '' : ' · ${reasonText(l, s.reason)}';
        return ListTile(
          key: ValueKey('scan-${s.seq}'),
          leading: Icon(stateIcon(s.state, online: online), semanticLabel: stateText(l, s.state, online: online)),
          title: Text(s.code, maxLines: 1, overflow: TextOverflow.ellipsis),
          subtitle: Text(
              '${stateText(l, s.state, online: online)}$reason · ${time.formatTimeOfDay(TimeOfDay.fromDateTime(s.capturedAt))}'),
          onTap: () => _details(context, s),
        );
      },
    );
  }

  Future<void> _details(BuildContext context, ScanRecord s) async {
    final l = L.of(context);
    await showModalBottomSheet<void>(
      context: context,
      builder: (ctx) => Padding(
        padding: const EdgeInsets.all(20),
        child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(s.code, style: Theme.of(ctx).textTheme.titleMedium),
          const SizedBox(height: 8),
          Text('#${s.seq} · ${stateText(l, s.state, online: online)}'
              '${s.reason == null ? '' : ' · ${reasonText(l, s.reason)}'}'),
          const SizedBox(height: 16),
          if (s.state.canDiscard)
            FilledButton.icon(
              icon: const Icon(Icons.delete),
              label: Text(l.discard),
              onPressed: () async {
                await book.discard(s.seq);
                if (ctx.mounted) Navigator.pop(ctx);
              },
            )
          else if (s.state.isSentUnconfirmed)
            Row(children: [
              const Icon(Icons.lock_clock),
              const SizedBox(width: 12),
              Expanded(child: Text(l.cannotDiscard)),
            ]),
        ]),
      ),
    );
  }
}
