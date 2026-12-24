// Live connection to the active PC: socket, keepalive and reconnection (SPEC §6.4).
// Every byte goes through the Rust `Link`; this file only moves bytes and timers.

import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' as frb show Int64List;

import 'discovery.dart';
import 'model.dart';
import 'rust/api.dart' as ffi;
import 'scan_book.dart';
import 'store.dart';

enum LinkStatus {
  /// Not trying (app in background or no PC).
  idle,
  connecting,

  /// Connected and synchronised: scans go live.
  online,

  /// Waiting before the next attempt.
  offline,

  /// The PC does not accept this phone any more; pairing again is needed.
  unpaired,
}

/// Backoff of SPEC §6.4: 0.5, 1, 2, 4, 8 s, then every 10 s, ±20 % jitter.
Duration backoff(int attempt, Random rng) {
  const steps = [500, 1000, 2000, 4000, 8000];
  final base = attempt < steps.length ? steps[attempt] : 10000;
  final jitter = 1 + (rng.nextDouble() * 0.4 - 0.2);
  return Duration(milliseconds: (base * jitter).round());
}

class Connection extends ChangeNotifier {
  Connection({
    required this.book,
    required this.store,
    required this.secret,
    required this.device,
    this.connectTimeout = const Duration(seconds: 3),
  });

  final ScanBook book;
  final Store store;
  final Uint8List secret;
  final ffi.DeviceInfo device;
  final Duration connectTimeout;

  PcRecord get pc => book.pc;

  LinkStatus status = LinkStatus.idle;

  /// Last error code from the PC (`not_paired`, `revoked`, `version`…) or `not_the_pc`.
  String? lastError;

  Socket? _socket;
  ffi.Link? _link;
  StreamSubscription<Uint8List>? _sub;
  Timer? _retry;
  Timer? _ping;
  Timer? _dead;
  int _attempt = 0;
  bool _running = false;
  int _generation = 0;
  Future<void> _events = Future.value();
  final _rng = Random();

  void start() {
    if (_running) return;
    _running = true;
    _attempt = 0;
    _schedule(Duration.zero);
  }

  /// Back in the foreground: retry immediately (SPEC §6.4).
  void resume() {
    if (!_running) return start();
    if (status == LinkStatus.offline) {
      _attempt = 0;
      _schedule(Duration.zero);
    }
  }

  void stop() {
    _running = false;
    _retry?.cancel();
    _close();
    _set(LinkStatus.idle);
  }

  void _set(LinkStatus s) {
    if (status == s) return;
    status = s;
    notifyListeners();
  }

  void _schedule(Duration d) {
    _retry?.cancel();
    _retry = Timer(d, () => unawaited(_connect()));
  }

  Future<void> _connect() async {
    if (!_running || _socket != null) return;
    _set(LinkStatus.connecting);
    final gen = ++_generation;
    final candidates = <String>{
      if (pc.lastAddress != null) pc.lastAddress!,
      ...pc.addresses,
    };
    Socket? socket;
    String? used;
    var port = pc.port;
    for (final a in candidates) {
      socket = await _tryConnect(a, port);
      if (socket != null) {
        used = a;
        break;
      }
    }
    if (socket == null) {
      final found = await lookupPc(pc.shortId);
      if (found != null) {
        socket = await _tryConnect(found.address, found.port);
        if (socket != null) {
          used = found.address;
          port = found.port;
        }
      }
    }
    if (!_running || gen != _generation) {
      socket?.destroy();
      return;
    }
    if (socket == null) return _failed();

    try {
      _link = ffi.Link.session(secret: secret, pcPublicKey: pc.publicKey);
    } on ffi.LinkError {
      socket.destroy();
      return _failed();
    }
    _socket = socket;
    // Write errors after the PC closed are reported through onDone/onError below.
    unawaited(socket.done.catchError((Object _) {}));
    socket.setOption(SocketOption.tcpNoDelay, true);
    if (used != pc.lastAddress || port != pc.port) {
      pc
        ..lastAddress = used
        ..port = port;
      unawaited(store.updatePcInfo(pc));
    }
    _sub = socket.listen(
      (data) => _onData(gen, data),
      // Closing goes through the same queue as events, so an `error` the PC sent just
      // before closing is still handled.
      onError: (_) => _enqueue(() => _lost(gen)),
      onDone: () => _enqueue(() => _lost(gen)),
      cancelOnError: true,
    );
    _write(_link!.takeInitial());
    _armDeadTimer(gen);
  }

  Future<Socket?> _tryConnect(String address, int port) async {
    try {
      return await Socket.connect(address, port, timeout: connectTimeout);
    } catch (_) {
      return null;
    }
  }

  void _failed() {
    _set(LinkStatus.offline);
    if (!_running) return;
    _schedule(backoff(_attempt++, _rng));
  }

  void _write(Uint8List bytes) {
    if (bytes.isEmpty) return;
    try {
      _socket?.add(bytes);
    } catch (_) {
      // The socket is closing; onDone handles the rest.
    }
  }

  void _armDeadTimer(int gen) {
    _dead?.cancel();
    _dead = Timer(const Duration(seconds: 15), () => _lost(gen));
  }

  void _onData(int gen, Uint8List data) {
    if (gen != _generation || _link == null) return;
    _armDeadTimer(gen);
    final ffi.Pushed pushed;
    try {
      pushed = _link!.push(bytes: data);
    } on ffi.LinkError catch (e) {
      if (e.kind == ffi.LinkErrorKind.notThePc) lastError = 'not_the_pc';
      return _lost(gen);
    }
    _write(pushed.send);
    for (final ev in pushed.events) {
      // Events wait their turn; the "no reply" timers must not.
      if (ev.statuses.isNotEmpty) book.heard([for (final s in ev.statuses) s.seq]);
      _enqueue(() => _onEvent(gen, ev));
    }
  }

  /// Events are handled strictly in order, even when one needs the database. A failing
  /// handler drops the connection instead of stalling the queue.
  void _enqueue(FutureOr<void> Function() f) {
    _events = _events.then((_) => f()).catchError((Object _) {
      _lost(_generation);
    });
  }

  /// The link of generation [gen], or `null` once it was closed (also after an await).
  ffi.Link? _live(int gen) => gen == _generation ? _link : null;

  Future<void> _onEvent(int gen, ffi.PcEvent ev) async {
    if (gen != _generation || _link == null) return;
    switch (ev.kind) {
      case ffi.PcEventKind.connected:
        final next = await store.nextSeq(pc.id);
        final link = _live(gen);
        if (link == null) return;
        _write(link.hello(
          info: device,
          nextSeq: next,
          unconfirmed: frb.Int64List.raw(Int64List.fromList(book.unconfirmed)),
          profilesRev: pc.profilesRev,
        ));
      case ffi.PcEventKind.welcome:
        lastError = null;
        final name = ev.pcName;
        if (name != null && name != pc.name) {
          pc.name = name;
          unawaited(store.updatePcInfo(pc));
        }
        _setState(ev.state);
      case ffi.PcEventKind.sync_:
        await book.applyStatuses(_items(ev));
        if (gen != _generation) return;
        _attempt = 0;
        final link = _live(gen);
        if (link == null) return;
        // `cancel` by release exists from protocol 1.1; an older PC has no countdown either.
        book.linkReady(_sendScan, canceller: link.canCancelRelease() ? _cancelRelease : null);
        _startPing(gen);
        _set(LinkStatus.online);
      case ffi.PcEventKind.ack:
        await book.applyStatuses(_items(ev));
      case ffi.PcEventKind.state:
        _setState(ev.state);
      case ffi.PcEventKind.profiles:
        pc
          ..profilesRev = ev.profilesRev ?? pc.profilesRev
          ..profilesJson = ev.profilesJson;
        await store.updatePcInfo(pc);
        await book.profilesUpdated();
      case ffi.PcEventKind.error:
        lastError = ev.errorCode;
        if (ev.errorCode == 'not_paired' || ev.errorCode == 'revoked') {
          _running = false;
          _close();
          _set(LinkStatus.unpaired);
          return;
        }
        _lost(gen);
      case ffi.PcEventKind.countdown:
        final id = ev.countdownRelease;
        final seconds = ev.countdownSeconds;
        if (id != null && seconds != null) book.countdown(id, seconds, ev.countdownTarget);
      case ffi.PcEventKind.pong:
      case ffi.PcEventKind.ignored:
        break;
    }
  }

  void _setState(ffi.PcStateInfo? s) {
    if (s == null) return;
    book.linkState(s.typing, s.reason, s.queue, s.warnings);
  }

  List<(int, String, String?)> _items(ffi.PcEvent ev) =>
      [for (final s in ev.statuses) (s.seq, s.status, s.reason)];

  bool _sendScan(ScanRecord s, {String? release}) {
    final link = _link;
    if (link == null || _socket == null) return false;
    try {
      _write(link.scan(
        seq: s.seq,
        code: s.code,
        format: s.format,
        atMs: s.capturedAt.millisecondsSinceEpoch,
        profile: s.profile,
        fields: s.fields,
        release: release,
      ));
      return true;
    } on ffi.LinkError {
      return false;
    }
  }

  bool _cancelRelease(String release) {
    final link = _link;
    if (link == null || _socket == null) return false;
    try {
      _write(link.cancelRelease(release: release));
      return true;
    } on ffi.LinkError {
      return false;
    }
  }

  void _startPing(int gen) {
    _ping?.cancel();
    _ping = Timer.periodic(const Duration(seconds: 5), (_) {
      if (gen != _generation || _link == null) return;
      try {
        _write(_link!.ping());
      } on ffi.LinkError {
        _lost(gen);
      }
    });
  }

  void _lost(int gen) {
    if (gen != _generation) return;
    _close();
    if (_running) _failed();
  }

  void _close() {
    _generation++;
    _ping?.cancel();
    _dead?.cancel();
    unawaited(_sub?.cancel());
    _sub = null;
    _socket?.destroy();
    _socket = null;
    _link?.dispose();
    _link = null;
    book.linkLost();
  }

  @override
  void dispose() {
    stop();
    super.dispose();
  }
}
