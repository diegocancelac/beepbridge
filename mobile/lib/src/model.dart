// Data kept on the phone (SPEC §9.4).

import 'dart:convert';
import 'dart:typed_data';

/// ID of the profile every PC has (SPEC §8).
const defaultProfileId = 'default';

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
    this.profile = defaultProfileId,
    this.batch = 0,
    this.resentOf,
  }) : updatedAt = updatedAt ?? capturedAt;

  final String pcId;
  final int seq;
  final String code;
  final String format;
  final DateTime capturedAt;

  /// Profile ID the scan was captured with; the PC types it with that profile.
  final String profile;

  /// Batch number the scan was captured in (0 for scans from before batches).
  final int batch;

  /// `seq` of the uncertain scan this one was created from ("Resend"), if any.
  final int? resentOf;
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
        profile: profile,
        batch: batch,
        resentOf: resentOf,
      );
}

/// A profile of a PC as the phone caches it (SPEC §8). Read-only: profiles are edited on the PC.
class PhoneProfile {
  const PhoneProfile(this.id, this.name, {this.needsFields = false});

  final String id;
  final String name;

  /// The profile defines fields. This app cannot ask for or send them yet (phase 3), so the
  /// profile is listed but cannot be picked: every scan would be rejected.
  final bool needsFields;

  bool get selectable => !needsFields;
}

/// Parses the cached `profiles.items` JSON. Anything unreadable gives only the built-in
/// profile, so scanning keeps working; the built-in profile is always listed first.
List<PhoneProfile> parseProfiles(String? json) {
  const builtin = PhoneProfile(defaultProfileId, 'Default');
  if (json == null || json.isEmpty) return const [builtin];
  try {
    final items = jsonDecode(json) as List;
    final out = <PhoneProfile>[];
    for (final raw in items) {
      final m = raw as Map<String, dynamic>;
      final id = m['id'] as String;
      final name = (m['name'] as String?)?.trim() ?? '';
      final fields = (m['fields'] as List?) ?? const [];
      if (id.isEmpty || out.any((p) => p.id == id)) continue;
      out.add(PhoneProfile(id, name.isEmpty ? id : name, needsFields: fields.isNotEmpty));
    }
    final def = out.indexWhere((p) => p.id == defaultProfileId);
    if (def < 0) return [builtin, ...out];
    return [out[def], ...out.where((p) => p.id != defaultProfileId)];
  } catch (_) {
    return const [builtin];
  }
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
    this.activeProfile = defaultProfileId,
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

  /// Profile used for new scans on this PC (SPEC §8: the active profile is chosen per PC).
  String activeProfile;

  List<PhoneProfile> get profiles => parseProfiles(profilesJson);

  /// The active profile if the PC still offers it and this app can use it, else the built-in one.
  PhoneProfile get effectiveProfile {
    final all = profiles;
    return all.firstWhere((p) => p.id == activeProfile && p.selectable, orElse: () => all.first);
  }

  String get displayName => (localName?.isNotEmpty ?? false) ? localName! : name;

  /// Short ID announced in the mDNS TXT record: first 8 bytes of the ID.
  String get shortId => id.substring(0, 16);
}
