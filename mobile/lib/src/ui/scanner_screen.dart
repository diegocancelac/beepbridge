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
import 'banner.dart';
import 'pc_detail_screen.dart';
import 'pending_screen.dart';
import 'pcs_screen.dart';
import 'settings_screen.dart';
import 'texts.dart';
import 'theme.dart';

/// Scanner formats by the names the settings and the scan records use.
const scanFormatByName = {
  'qr': BarcodeFormat.qrCode,
  'ean13': BarcodeFormat.ean13,
  'ean8': BarcodeFormat.ean8,
  'upca': BarcodeFormat.upcA,
  'upce': BarcodeFormat.upcE,
  'code128': BarcodeFormat.code128,
  'code39': BarcodeFormat.code39,
  'itf': BarcodeFormat.itf14,
  'datamatrix': BarcodeFormat.dataMatrix,
  'code93': BarcodeFormat.code93,
  'codabar': BarcodeFormat.codabar,
  'pdf417': BarcodeFormat.pdf417,
  'aztec': BarcodeFormat.aztec,
};

List<BarcodeFormat> barcodeFormats(Iterable<String> names) =>
    [for (final n in names) ?scanFormatByName[n]];

/// Size of the aim window on the preview (logical pixels).
const aimSize = Size(240, 140);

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
  late bool _burst = app.settings.scanMode == 'burst';
  late final DuplicateGuard _guard = DuplicateGuard(
    mode: app.settings.duplicateMode,
    cooldown: Duration(seconds: app.settings.duplicateCooldownS),
  );
  late String _formatsKey = app.settings.formats.join(',');
  Size _view = Size.zero;
  DateTime _lastHint = DateTime.fromMillisecondsSinceEpoch(0);

  AppState get app => widget.app;

  @override
  void initState() {
    super.initState();
    if (widget.camera) _camera = _newCamera();
    app.settings.addListener(_settingsChanged);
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
    // `never-in-batch` needs what the batch already holds (the app may have restarted).
    final book = _book;
    if (book != null) unawaited(book.batchCodes().then(_guard.primeBatch));
    if (mounted) setState(() {});
  }

  /// Every frame is reported (`normal`): the duplicate guard decides what is a new scan, so
  /// burst mode never depends on the camera plugin's own filter.
  MobileScannerController _newCamera() => MobileScannerController(
        formats: barcodeFormats(app.settings.formats),
        detectionSpeed: DetectionSpeed.normal,
      );

  void _settingsChanged() {
    final s = app.settings;
    _guard
      ..mode = s.duplicateMode
      ..cooldown = Duration(seconds: s.duplicateCooldownS);
    final key = s.formats.join(',');
    if (key != _formatsKey && widget.camera) {
      // The plugin takes its formats when the controller is made.
      _formatsKey = key;
      _camera?.dispose();
      setState(() => _camera = _newCamera());
    }
  }

  @override
  void dispose() {
    app.removeListener(_bindBook);
    app.settings.removeListener(_settingsChanged);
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
        // A finished release (or a `sync` with many) is one notice, not one per scan.
        if (e.typedCount > 0) {
          messenger.hideCurrentSnackBar();
          messenger.showSnackBar(SnackBar(
            content: Row(children: [
              const Icon(Icons.check_circle),
              const SizedBox(width: 12),
              Expanded(child: Text(l.typedSummary(e.typedCount))),
            ]),
            duration: const Duration(seconds: 4),
          ));
        }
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

  Rect? get _aim => _view.isEmpty
      ? null
      : Rect.fromCenter(
          center: _view.center(Offset.zero),
          width: aimSize.width < _view.width ? aimSize.width : _view.width,
          height: aimSize.height < _view.height ? aimSize.height : _view.height,
        );

  Future<void> _onDetect(BarcodeCapture capture) async {
    final book = _book;
    if (_paused || book == null) return;
    // Only codes inside the aim window count; the one closest to its centre wins.
    final aim = _aim;
    final inAim = <Barcode>[];
    final centres = <Offset?>[];
    for (final b in capture.barcodes) {
      if (aim != null && !aimAccepts(b.corners, capture.size, _view, aim)) continue;
      inAim.add(b);
      centres.add(aim == null ? null : centreOnPreview(b.corners, capture.size, _view));
    }
    if (inAim.isEmpty) return;
    final b = inAim[closestToAim(centres, aim ?? Rect.zero)];
    final value = b.rawValue;
    if (value == null || value.isEmpty) {
      _hint(L.of(context).binaryRejected);
      return;
    }
    if (!_guard.allow(value, DateTime.now())) {
      if (_guard.explainsRefusals) _hint(L.of(context).duplicateIgnored(value));
      return;
    }
    if (!_burst) {
      // Single mode: one scan, show the result, the camera pauses until tapped.
      setState(() => _paused = true);
      await _camera?.pause();
    }
    await book.capture(value, formatName(b.format));
  }

  /// A short notice that is not repeated every frame while the same label stays in view.
  void _hint(String text) {
    final now = DateTime.now();
    if (now.difference(_lastHint) < const Duration(seconds: 3) || !mounted) return;
    _lastHint = now;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
  }

  Future<void> _setBurst(bool burst) async {
    setState(() => _burst = burst);
    if (burst && _paused) await _resume();
  }

  Future<void> _resume() async {
    if (!_paused) return;
    setState(() => _paused = false);
    await _camera?.start();
  }

  Future<void> _startBatch(ScanBook book) async {
    await book.newBatch();
    _guard.newBatch();
    if (!mounted) return;
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(L.of(context).newBatchStarted(book.batch))));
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
                  child: ActionChip(
                    avatar: const Icon(Icons.schedule, size: 16, color: Attention.pendingFg),
                    backgroundColor: Attention.pendingBg,
                    label: Text(l.pendingBadge(book.pendingCount),
                        style: const TextStyle(color: Attention.pendingFg)),
                    onPressed: () => _review(book),
                  ),
                ),
              IconButton(
                tooltip: _burst ? l.modeToSingle : l.modeToBurst,
                icon: Icon(_burst ? Icons.burst_mode : Icons.looks_one),
                onPressed: () => _setBurst(!_burst),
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
              PopupMenuButton<String>(
                onSelected: (_) => _startBatch(book),
                itemBuilder: (_) => [PopupMenuItem(value: 'batch', child: Text(l.newBatch))],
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
      child: LayoutBuilder(builder: (context, box) {
        _view = box.biggest;
        return GestureDetector(
        onTap: _resume,
        child: Stack(fit: StackFit.expand, children: [
          MobileScanner(
            key: ObjectKey(_camera),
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
              width: aimSize.width,
              height: aimSize.height,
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
          // The mode is written out, not only shown by the app bar icon.
          Positioned(
            left: 8,
            top: 8,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
              decoration: BoxDecoration(color: Colors.black54, borderRadius: BorderRadius.circular(12)),
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Icon(_burst ? Icons.burst_mode : Icons.looks_one, size: 14, color: Colors.white),
                const SizedBox(width: 4),
                Text(_burst ? l.modeBurst : l.modeSingle,
                    style: const TextStyle(color: Colors.white, fontSize: 12)),
              ]),
            ),
          ),
        ]),
      );
      }),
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
      out.add(AttentionBanner(icon: Icons.error, text: text, error: true));
    }
    if (book.ready && book.typing == 'paused') {
      out.add(AttentionBanner(icon: Icons.pause_circle, text: l.pcPaused));
    } else if (book.ready && book.typing == 'unavailable') {
      out.add(AttentionBanner(
          icon: Icons.keyboard_hide, text: l.pcUnavailable(reasonText(l, book.typingReason))));
    }
    if (book.warnings.contains('scan_log_failing')) {
      out.add(AttentionBanner(icon: Icons.warning, text: l.warningScanLog));
    }
    out.add(CountdownBanners(book: book));
    if (book.unsentCount > 0) {
      out.add(AttentionBanner(
        icon: Icons.schedule,
        text: l.backlogBanner(book.unsentCount, book.pc.displayName),
        actions: [
          BannerButton(label: l.review, onPressed: () => _review(book)),
          BannerButton(label: l.send, onPressed: () => _sendBacklog(book)),
          BannerButton(label: l.discardAll, onPressed: () => _confirmDiscard(book)),
        ],
      ));
    }
    if (book.unconfirmedCount > 0 && conn.status != LinkStatus.online) {
      out.add(AttentionBanner(
          icon: Icons.sync_problem, text: l.unconfirmedBanner(book.unconfirmedCount)));
    }
    if (book.uncertain.isNotEmpty) {
      out.add(AttentionBanner(
        icon: Icons.help,
        text: l.uncertainBanner(book.uncertain.length),
        actions: [BannerButton(label: l.review, onPressed: () => _review(book))],
      ));
    }
    return out;
  }

  void _review(ScanBook book) => Navigator.push(
      context, MaterialPageRoute<void>(builder: (_) => PendingScreen(book: book)));

  Future<void> _sendBacklog(ScanBook book) async {
    final l = L.of(context);
    final blocked = book.sendBlockedReason;
    if (blocked != null) {
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(l.cannotSend(reasonText(l, blocked)))));
      return;
    }
    await book.release();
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
