// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class LEn extends L {
  LEn([String locale = 'en']) : super(locale);

  @override
  String get appTitle => 'BeepBridge';

  @override
  String get ok => 'OK';

  @override
  String get cancel => 'Cancel';

  @override
  String get save => 'Save';

  @override
  String get close => 'Close';

  @override
  String get welcomeTitle => 'Your phone, a wireless scanner';

  @override
  String get welcomeBody =>
      'Scan barcodes and QR codes with the camera. BeepBridge types them on your PC, as if you had typed them, over your local network only. No accounts, no cloud.';

  @override
  String get welcomeCamera =>
      'BeepBridge needs the camera to read codes. Images never leave the phone.';

  @override
  String get welcomeStart => 'Start';

  @override
  String get pcsTitle => 'PCs';

  @override
  String get pcsEmpty =>
      'No PC paired yet. Open BeepBridge on your PC and choose Pair a phone.';

  @override
  String get addPc => 'Add PC';

  @override
  String get addPcTitle => 'Add PC';

  @override
  String get scanPairQr => 'Scan the QR shown by BeepBridge on your PC.';

  @override
  String get enterManually => 'Enter manually';

  @override
  String get address => 'Address';

  @override
  String get port => 'Port';

  @override
  String get code => '6-digit code';

  @override
  String get pair => 'Pair';

  @override
  String get pairing => 'Pairing…';

  @override
  String pairedWith(String name) {
    return 'Paired with $name';
  }

  @override
  String get fingerprint => 'Fingerprint';

  @override
  String get fingerprintHelp =>
      'It should match the fingerprint shown on the PC.';

  @override
  String get pairFailedUnreachable =>
      'Cannot reach the PC. Check that both are on the same network and that BeepBridge is open on the PC.';

  @override
  String get pairFailedRefused =>
      'The PC refused the pairing. Check the code, or start pairing again on the PC.';

  @override
  String get pairFailedTimeout => 'The PC did not answer in time.';

  @override
  String get pairFailedProtocol =>
      'Pairing failed: unexpected reply from the PC.';

  @override
  String get invalidQr => 'This QR is not a BeepBridge pairing code.';

  @override
  String get invalidCode => 'The code has 6 digits.';

  @override
  String get invalidAddress => 'Enter the PC\'s IP address.';

  @override
  String get invalidPort => 'Enter a port between 1 and 65535.';

  @override
  String get statusOnline => 'Connected';

  @override
  String get statusOffline => 'Not connected';

  @override
  String get statusConnecting => 'Connecting…';

  @override
  String get statusUnpaired => 'Not paired any more';

  @override
  String get statusIdle => 'Idle';

  @override
  String get pcPaused => 'Typing is paused on the PC';

  @override
  String pcUnavailable(String reason) {
    return 'The PC cannot type: $reason';
  }

  @override
  String get manualEntry => 'Type a code';

  @override
  String get manualEntryHint => 'Code';

  @override
  String get send => 'Send';

  @override
  String get torch => 'Torch';

  @override
  String get lastScans => 'Last scans';

  @override
  String get noScans => 'Scan a code to send it to the PC.';

  @override
  String get warningScanLog =>
      'The PC cannot write its scan log. Scans are still typed.';

  @override
  String get cameraDenied =>
      'Camera permission denied. Allow it in the system settings, or type codes by hand.';

  @override
  String get binaryRejected => 'This code has no text and cannot be typed.';

  @override
  String pendingBadge(int count) {
    return '$count pending';
  }

  @override
  String backlogBanner(int count, String pc) {
    return '$count scans not sent to $pc. In this version they can only be discarded; new scans wait behind them.';
  }

  @override
  String unconfirmedBanner(int count) {
    return '$count scans sent but not confirmed. Waiting for the PC to say whether they were typed.';
  }

  @override
  String get discard => 'Discard';

  @override
  String get discardAll => 'Discard unsent';

  @override
  String discardConfirm(int count) {
    return 'Discard $count unsent scans? They were never typed.';
  }

  @override
  String get cannotDiscard =>
      'Sent and not confirmed: the PC may have typed it. It cannot be discarded until the PC says what happened.';

  @override
  String pendingNotice(String reason, int count) {
    return 'Saved as pending — not typed ($reason). Pending: $count';
  }

  @override
  String noReplyNotice(int count) {
    return 'No reply from the PC — not confirmed as typed. Pending: $count';
  }

  @override
  String failedNotice(String reason) {
    return 'Not typed: $reason';
  }

  @override
  String uncertainNotice(String reason) {
    return 'The PC cannot tell whether it was typed ($reason). Check the target app.';
  }

  @override
  String get dismiss => 'Dismiss';

  @override
  String get stateUnsent => 'Not sent';

  @override
  String get stateSent => 'Sending';

  @override
  String get stateQueued => 'In PC queue';

  @override
  String get stateUnconfirmed => 'Sent, not confirmed';

  @override
  String get stateTyped => 'Typed';

  @override
  String get stateRejected => 'Rejected';

  @override
  String get stateFailed => 'Failed';

  @override
  String get stateUncertain => 'Uncertain';

  @override
  String get stateDiscarded => 'Discarded';

  @override
  String get pcDetailTitle => 'PC';

  @override
  String get localName => 'Name on this phone';

  @override
  String get forgetPc => 'Forget this PC';

  @override
  String forgetConfirm(String pc) {
    return 'Forget $pc? Its key and scans are deleted from this phone. To use it again you must pair again; remove this phone on the PC too.';
  }

  @override
  String forgetWarning(int count) {
    return '$count scans were sent and never confirmed. The PC may already have typed them.';
  }

  @override
  String get forget => 'Forget';

  @override
  String get errorNotPaired =>
      'This PC no longer accepts this phone. Forget it and pair again.';

  @override
  String get errorNotThePc => 'The PC at this address is not the paired one.';

  @override
  String get errorVersion =>
      'The PC runs an incompatible BeepBridge version. Update both apps.';

  @override
  String get settingsTitle => 'Settings';

  @override
  String get language => 'Language';

  @override
  String get system => 'System';

  @override
  String get theme => 'Theme';

  @override
  String get themeLight => 'Light';

  @override
  String get themeDark => 'Dark';

  @override
  String get sound => 'Sound';

  @override
  String get vibration => 'Vibration';

  @override
  String get soundHelp =>
      'Turning sound or vibration off silences every outcome; notices are still shown.';

  @override
  String get keepScreenOn => 'Keep the screen on while scanning';

  @override
  String get phoneName => 'Phone name shown on the PC';

  @override
  String get about => 'About';

  @override
  String aboutVersion(String version) {
    return 'Version $version';
  }

  @override
  String get aboutLicense => 'GPL-3.0';

  @override
  String get aboutCreatedBy => 'Created by diegocancela.cc';

  @override
  String get aboutSource => 'Source code';

  @override
  String get aboutThirdParty => 'Third-party licenses';

  @override
  String get linkOpenFailed => 'Could not open the link.';

  @override
  String get licenses => 'Licenses';

  @override
  String get reasonOffline => 'not connected';

  @override
  String get reasonBacklog => 'unsent scans waiting';

  @override
  String get reasonNoReply => 'no reply from the PC';

  @override
  String get reasonPaused => 'typing paused';

  @override
  String get reasonInjectionUnavailable => 'the PC cannot type';

  @override
  String get reasonPermissionMissing => 'permission to type missing on the PC';

  @override
  String get reasonScreenLocked => 'PC screen locked';

  @override
  String get reasonSelfFocused => 'BeepBridge window has focus on the PC';

  @override
  String get reasonSecureInput => 'secure input on the PC';

  @override
  String get reasonModifiersHeld => 'a key was held on the PC';

  @override
  String get reasonProfileMissing => 'profile not found';

  @override
  String get reasonMissingField => 'required field missing';

  @override
  String get reasonCharset => 'characters not allowed';

  @override
  String get reasonTooLong => 'code too long';

  @override
  String get reasonBinary => 'binary or empty code';

  @override
  String get reasonQueueFull => 'PC queue full';

  @override
  String get reasonCrashed => 'PC closed unexpectedly';

  @override
  String get reasonPurged => 'too old to verify';

  @override
  String get reasonUnknown => 'the PC never received it';

  @override
  String get reasonOther => 'other reason';

  @override
  String get profileSection => 'Profile';

  @override
  String get profileHelp =>
      'What the PC types around each code. Profiles are edited on the PC.';

  @override
  String get profileNeedsFields =>
      'Uses fields, which this app version cannot fill in yet';

  @override
  String profileGoneNotice(String name) {
    return 'The PC no longer offers the profile “$name”. Using Default.';
  }

  @override
  String get modeSingle => 'Single';

  @override
  String get modeBurst => 'Burst';

  @override
  String get modeToBurst => 'Switch to burst mode (keeps scanning)';

  @override
  String get modeToSingle => 'Switch to single mode (one scan, then pause)';

  @override
  String duplicateIgnored(String code) {
    return 'Already scanned: $code';
  }

  @override
  String get newBatch => 'New batch';

  @override
  String newBatchStarted(int n) {
    return 'Batch $n started';
  }

  @override
  String get scanningSection => 'Scanning';

  @override
  String get defaultMode => 'Mode when the scanner opens';

  @override
  String get duplicateGuard => 'Duplicate guard';

  @override
  String get duplicateGuardLeaving =>
      'Same code again only after it left the frame';

  @override
  String get duplicateGuardBatch => 'Each code once per batch';

  @override
  String get duplicateGuardCooldown => 'Same code again after a pause';

  @override
  String get duplicateCooldownSeconds => 'Pause (seconds)';

  @override
  String get formatsTitle => 'Barcode formats';

  @override
  String get formatsHelp =>
      'Fewer formats mean fewer misreads. At least one stays on.';
}
