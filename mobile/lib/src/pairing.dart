// Pairing with a PC (SPEC §5.2). QR and manual entry end up here with the same data.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_rust_bridge/flutter_rust_bridge.dart' as frb show Int64List;

import 'model.dart';
import 'rust/api.dart' as ffi;

enum PairFailure {
  /// No address answered.
  unreachable,

  /// The PC closed without `welcome`: wrong code, or its pairing window is closed.
  refused,
  timeout,
  protocol,
}

class PairException implements Exception {
  const PairException(this.failure);

  final PairFailure failure;

  @override
  String toString() => 'PairException($failure)';
}

/// Runs pairing and returns the new PC. It is complete only once `welcome` has been read.
Future<PcRecord> pairWithPc({
  required List<String> addresses,
  required int port,
  required String code,
  required Uint8List secret,
  required ffi.DeviceInfo device,
  Duration timeout = const Duration(seconds: 15),
}) async {
  Socket? socket;
  String? used;
  for (final a in addresses) {
    try {
      socket = await Socket.connect(a, port, timeout: const Duration(seconds: 3));
      used = a;
      break;
    } catch (_) {}
  }
  if (socket == null) throw const PairException(PairFailure.unreachable);
  // Write errors (the PC closing on a wrong code) surface here; the listener reports them.
  unawaited(socket.done.catchError((Object _) {}));

  final ffi.Link link;
  try {
    link = ffi.Link.pair(code: code, secret: secret, info: device);
  } on ffi.LinkError {
    socket.destroy();
    throw const PairException(PairFailure.protocol);
  }
  final done = Completer<PcRecord>();
  late final StreamSubscription<Uint8List> sub;

  void fail(PairFailure f) {
    if (!done.isCompleted) done.completeError(PairException(f));
  }

  sub = socket.listen(
    (data) {
      final ffi.Pushed p;
      try {
        p = link.push(bytes: data);
      } on ffi.LinkError catch (e) {
        return fail(e.kind == ffi.LinkErrorKind.wrongCode
            ? PairFailure.refused
            : PairFailure.protocol);
      }
      if (p.send.isNotEmpty) socket!.add(p.send);
      for (final ev in p.events) {
        switch (ev.kind) {
          case ffi.PcEventKind.connected:
            socket!.add(link.hello(
              info: device,
              nextSeq: 1,
              unconfirmed: frb.Int64List(0),
              profilesRev: 0,
            ));
          case ffi.PcEventKind.welcome:
            final pc = ev.paired;
            if (pc == null) return fail(PairFailure.protocol);
            if (!done.isCompleted) {
              done.complete(PcRecord(
                id: pc.id,
                name: pc.name,
                publicKey: Uint8List.fromList(pc.publicKey),
                fingerprint: pc.fingerprint,
                addresses: addresses,
                port: port,
                lastAddress: used,
                pairedAt: DateTime.now(),
              ));
            }
          case ffi.PcEventKind.error:
            fail(PairFailure.refused);
          default:
            break;
        }
      }
    },
    onError: (_) => fail(PairFailure.refused),
    onDone: () => fail(PairFailure.refused),
    cancelOnError: true,
  );
  socket.add(link.takeInitial());
  try {
    return await done.future.timeout(timeout,
        onTimeout: () => throw const PairException(PairFailure.timeout));
  } finally {
    await sub.cancel();
    socket.destroy();
    link.dispose();
  }
}
