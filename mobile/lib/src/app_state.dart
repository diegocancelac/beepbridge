// Application state: storage, identity, paired PCs and the active PC's connection.

import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:wakelock_plus/wakelock_plus.dart';

import 'connection.dart';
import 'feedback.dart';
import 'model.dart';
import 'rust/api.dart' as ffi;
import 'scan_book.dart';
import 'settings.dart';
import 'store.dart';

/// Version shown to PCs; kept in step with pubspec.yaml and the Cargo workspace.
const appVersion = '0.1.0';

/// Builds the live connection of a PC. Tests replace it to run without a network.
typedef ConnectionFactory = Connection Function(ScanBook book);

class AppState extends ChangeNotifier with WidgetsBindingObserver {
  AppState(this.store, this.settings, this.identity, {this.connectionFactory})
      : player = FeedbackPlayer(settings);

  final Store store;
  final Settings settings;
  final ffi.Identity identity;
  final FeedbackPlayer player;
  final ConnectionFactory? connectionFactory;

  List<PcRecord> pcs = [];
  ScanBook? book;
  Connection? connection;
  bool _scannerVisible = false;

  ffi.DeviceInfo get device => ffi.DeviceInfo(
        name: settings.phoneName,
        platform: Platform.operatingSystem,
        app: appVersion,
      );

  PcRecord? get activePc => book?.pc;

  Future<void> init() async {
    WidgetsBinding.instance.addObserver(this);
    pcs = await store.pcs();
    final active = settings.activePc;
    if (active != null && pcs.any((p) => p.id == active)) {
      await activate(active);
    } else if (pcs.isNotEmpty) {
      await activate(pcs.first.id);
    }
    notifyListeners();
  }

  Future<void> addPc(PcRecord pc) async {
    await store.savePc(pc);
    pcs = await store.pcs();
    // Even when it is the active PC: its key, address and scans changed.
    await activate(pc.id, reload: true);
  }

  Future<void> activate(String id, {bool reload = false}) async {
    if (!reload && book?.pc.id == id) return;
    _disposeActive();
    final pc = pcs.firstWhere((p) => p.id == id);
    final b = ScanBook(store, pc, graceWindow: () => Duration(seconds: settings.graceS));
    await b.load();
    final c = connectionFactory?.call(b) ??
        Connection(book: b, store: store, secret: identity.secret, device: device);
    book = b;
    connection = c;
    await settings.set('active_pc', id);
    c.start();
    notifyListeners();
  }

  /// Picks the profile new scans use for [pc]. Returns `false` if it is not usable.
  Future<bool> selectProfile(PcRecord pc, String id) async {
    final b = book;
    if (b != null && b.pc.id == pc.id) {
      final ok = await b.selectProfile(id);
      if (ok) notifyListeners();
      return ok;
    }
    if (!pc.profiles.any((p) => p.id == id && p.selectable)) return false;
    pc.activeProfile = id;
    await store.updatePcInfo(pc);
    notifyListeners();
    return true;
  }

  Future<void> renamePc(PcRecord pc, String localName) async {
    pc.localName = localName.trim().isEmpty ? null : localName.trim();
    await store.updatePcInfo(pc);
    notifyListeners();
  }

  /// Forgets a PC: its key and scans are deleted. Sent-unconfirmed scans are lost with it,
  /// which is why the screen warns first.
  Future<void> forgetPc(PcRecord pc) async {
    if (book?.pc.id == pc.id) {
      _disposeActive();
      await settings.set('active_pc', null);
    }
    await store.forgetPc(pc.id);
    pcs = await store.pcs();
    if (book == null && pcs.isNotEmpty) await activate(pcs.first.id);
    notifyListeners();
  }

  void _disposeActive() {
    connection?.dispose();
    book?.dispose();
    connection = null;
    book = null;
  }

  /// The scanner keeps the screen on while visible (setting).
  void scannerVisible(bool visible) {
    _scannerVisible = visible;
    _applyWakelock();
  }

  void _applyWakelock() {
    WakelockPlus.toggle(enable: _scannerVisible && settings.keepScreenOn).catchError((_) {});
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // No foreground service: the connection lives only while the app is visible (§9.3).
    switch (state) {
      case AppLifecycleState.resumed:
        connection?.resume();
        _applyWakelock();
      case AppLifecycleState.paused:
      case AppLifecycleState.detached:
        connection?.stop();
      case AppLifecycleState.inactive:
      case AppLifecycleState.hidden:
        break;
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _disposeActive();
    player.dispose();
    super.dispose();
  }
}
