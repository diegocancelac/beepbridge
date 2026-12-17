// Data kept on the phone (SPEC §9.4).

import 'dart:typed_data';

/// State of one scan on the phone (SPEC §9.2).
///
/// Pending scans come in two classes that must never be confused:
/// - [unsent]: never written to a connection, or the PC said it does not have it or will
///   not type it (`deferred`, `unknown` in `sync`). It is held only by the phone and can be
///   discarded.
/// - "sent, unconfirmed" ([sent] and [queued]): written to a connection without a final
///   status yet. The PC may already have typed it, so it cannot be discarded until `sync`
///   says what happened; the only way out without `sync` is forgetting the PC.
enum ScanState {
  unsent,
  sent,
  queued,
  typed,
  rejected,
  failed,
  uncertain,
  discarded;

  bool get isFinal => switch (this) {
        typed || rejected || failed || uncertain || discarded => true,
        unsent || sent || queued => false,
      };

  bool get isSentUnconfirmed => this == sent || this == queued;

  bool get canDiscard => this == unsent;

  static ScanState parse(String s) =>
      ScanState.values.firstWhere((v) => v.name == s, orElse: () => ScanState.failed);
}

class ScanRecord {
  ScanRecord({
    required this.pcId,
    required this.seq,
    required this.code,
    required this.format,
    required this.capturedAt,
    required this.state,
    this.reason,
    DateTime? updatedAt,
  }) : updatedAt = updatedAt ?? capturedAt;

  final String pcId;
  final int seq;
  final String code;
  final String format;
  final DateTime capturedAt;
  ScanState state;

  /// Protocol reason (`paused`, `screen_locked`…) or a phone-side one (`offline`,
  /// `backlog`, `no_reply`).
  String? reason;
  DateTime updatedAt;

  ScanRecord copy() => ScanRecord(
        pcId: pcId,
        seq: seq,
        code: code,
        format: format,
        capturedAt: capturedAt,
        state: state,
        reason: reason,
        updatedAt: updatedAt,
      );
}

/// A paired PC as the phone remembers it.
class PcRecord {
  PcRecord({
    required this.id,
    required this.name,
    required this.publicKey,
    required this.fingerprint,
    required this.addresses,
    required this.port,
    required this.pairedAt,
    this.localName,
    this.lastAddress,
    this.nextSeq = 1,
    this.profilesRev = 0,
    this.profilesJson,
  });

  /// Device ID of the PC, hex.
  final String id;
  String name;
  String? localName;
  final Uint8List publicKey;
  final String fingerprint;
  List<String> addresses;
  int port;
  String? lastAddress;
  final DateTime pairedAt;

  /// Next `seq` for this PC. Persisted before a scan is shown as captured (SPEC §6.5).
  int nextSeq;
  int profilesRev;
  String? profilesJson;

  String get displayName => (localName?.isNotEmpty ?? false) ? localName! : name;

  /// Short ID announced in the mDNS TXT record: first 8 bytes of the ID.
  String get shortId => id.substring(0, 16);
}
