// Shared texts and icons for states and reasons. State is never shown by colour alone:
// every state has its own icon and label.

import 'package:material_ui/material_ui.dart';

import '../../l10n/app_localizations.dart';
import '../connection.dart';
import '../model.dart';

/// "Lot: A7 · Quantity: 3": the values saved with a scan, labelled and ordered as its profile
/// had them when it was taken. Empty values are left out.
String fieldSummary(ScanRecord s) {
  final ids = {...s.labels.keys.where(s.fields.containsKey), ...s.fields.keys};
  return [
    for (final id in ids)
      if (s.fields[id] case final v? when v.isNotEmpty) '${s.labels[id] ?? id}: $v',
  ].join(' · ');
}

String reasonText(L l, String? r) => switch (r) {
      null => '',
      'offline' => l.reasonOffline,
      'backlog' => l.reasonBacklog,
      'no_reply' => l.reasonNoReply,
      'paused' => l.reasonPaused,
      'injection_unavailable' => l.reasonInjectionUnavailable,
      'permission_missing' => l.reasonPermissionMissing,
      'screen_locked' => l.reasonScreenLocked,
      'self_focused' => l.reasonSelfFocused,
      'secure_input' => l.reasonSecureInput,
      'modifiers_held' => l.reasonModifiersHeld,
      'profile_missing' => l.reasonProfileMissing,
      'missing_field' => l.reasonMissingField,
      'charset' => l.reasonCharset,
      'too_long' => l.reasonTooLong,
      'binary' => l.reasonBinary,
      'queue_full' => l.reasonQueueFull,
      'crashed' => l.reasonCrashed,
      'purged' => l.reasonPurged,
      'focus_changed' => l.reasonFocusChanged,
      'release_cancelled' => l.reasonReleaseCancelled,
      'marked_typed' => l.reasonMarkedTyped,
      'unknown' => l.reasonUnknown,
      'deferred' => l.reasonOther,
      _ => l.reasonOther,
    };

/// [reasonText] of a scan. One typed in part was cut off by a change of window or, where the
/// PC cannot watch for one, by its screen locking: the protocol gives both the same reason.
String scanReasonText(L l, ScanRecord s) =>
    s.partlyTyped ? l.reasonTypingCut : reasonText(l, s.reason);

/// Label of a scan state. Sent and queued scans read "Sent, not confirmed" when the link
/// is down, so they are never mistaken for unsent ones.
String stateText(L l, ScanState s, {required bool online}) => switch (s) {
      ScanState.unsent => l.stateUnsent,
      ScanState.sent => online ? l.stateSent : l.stateUnconfirmed,
      ScanState.queued => online ? l.stateQueued : l.stateUnconfirmed,
      ScanState.typed => l.stateTyped,
      ScanState.rejected => l.stateRejected,
      ScanState.failed => l.stateFailed,
      ScanState.uncertain => l.stateUncertain,
      ScanState.discarded => l.stateDiscarded,
    };

/// [stateText] of a scan, saying so when only part of it was typed.
String scanStateText(L l, ScanRecord s, {required bool online}) =>
    s.partlyTyped ? l.statePartlyTyped : stateText(l, s.state, online: online);

IconData stateIcon(ScanState s, {required bool online}) => switch (s) {
      ScanState.unsent => Icons.schedule,
      ScanState.sent => online ? Icons.upload : Icons.sync_problem,
      ScanState.queued => online ? Icons.hourglass_top : Icons.sync_problem,
      ScanState.typed => Icons.check_circle,
      ScanState.rejected => Icons.block,
      ScanState.failed => Icons.error,
      ScanState.uncertain => Icons.help,
      ScanState.discarded => Icons.remove_circle_outline,
    };

String linkText(L l, LinkStatus s) => switch (s) {
      LinkStatus.online => l.statusOnline,
      LinkStatus.connecting => l.statusConnecting,
      LinkStatus.offline => l.statusOffline,
      LinkStatus.unpaired => l.statusUnpaired,
      LinkStatus.idle => l.statusIdle,
    };

IconData linkIcon(LinkStatus s) => switch (s) {
      LinkStatus.online => Icons.link,
      LinkStatus.connecting => Icons.sync,
      LinkStatus.offline => Icons.link_off,
      LinkStatus.unpaired => Icons.no_encryption,
      LinkStatus.idle => Icons.pause_circle_outline,
    };
