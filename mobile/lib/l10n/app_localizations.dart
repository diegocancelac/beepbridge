import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'app_localizations_en.dart';
import 'app_localizations_es.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of L
/// returned by `L.of(context)`.
///
/// Applications need to include `L.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/app_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: L.localizationsDelegates,
///   supportedLocales: L.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the L.supportedLocales
/// property.
abstract class L {
  L(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static L of(BuildContext context) {
    return Localizations.of<L>(context, L)!;
  }

  static const LocalizationsDelegate<L> delegate = _LDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('es'),
  ];

  /// No description provided for @appTitle.
  ///
  /// In en, this message translates to:
  /// **'BeepBridge'**
  String get appTitle;

  /// No description provided for @ok.
  ///
  /// In en, this message translates to:
  /// **'OK'**
  String get ok;

  /// No description provided for @cancel.
  ///
  /// In en, this message translates to:
  /// **'Cancel'**
  String get cancel;

  /// No description provided for @save.
  ///
  /// In en, this message translates to:
  /// **'Save'**
  String get save;

  /// No description provided for @close.
  ///
  /// In en, this message translates to:
  /// **'Close'**
  String get close;

  /// No description provided for @welcomeTitle.
  ///
  /// In en, this message translates to:
  /// **'Your phone, a wireless scanner'**
  String get welcomeTitle;

  /// No description provided for @welcomeBody.
  ///
  /// In en, this message translates to:
  /// **'Scan barcodes and QR codes with the camera. BeepBridge types them on your PC, as if you had typed them, over your local network only. No accounts, no cloud.'**
  String get welcomeBody;

  /// No description provided for @welcomeCamera.
  ///
  /// In en, this message translates to:
  /// **'BeepBridge needs the camera to read codes. Images never leave the phone.'**
  String get welcomeCamera;

  /// No description provided for @welcomeStart.
  ///
  /// In en, this message translates to:
  /// **'Start'**
  String get welcomeStart;

  /// No description provided for @pcsTitle.
  ///
  /// In en, this message translates to:
  /// **'PCs'**
  String get pcsTitle;

  /// No description provided for @pcsEmpty.
  ///
  /// In en, this message translates to:
  /// **'No PC paired yet. Open BeepBridge on your PC and choose Pair a phone.'**
  String get pcsEmpty;

  /// No description provided for @addPc.
  ///
  /// In en, this message translates to:
  /// **'Add PC'**
  String get addPc;

  /// No description provided for @addPcTitle.
  ///
  /// In en, this message translates to:
  /// **'Add PC'**
  String get addPcTitle;

  /// No description provided for @scanPairQr.
  ///
  /// In en, this message translates to:
  /// **'Scan the QR shown by BeepBridge on your PC.'**
  String get scanPairQr;

  /// No description provided for @enterManually.
  ///
  /// In en, this message translates to:
  /// **'Enter manually'**
  String get enterManually;

  /// No description provided for @address.
  ///
  /// In en, this message translates to:
  /// **'Address'**
  String get address;

  /// No description provided for @port.
  ///
  /// In en, this message translates to:
  /// **'Port'**
  String get port;

  /// No description provided for @code.
  ///
  /// In en, this message translates to:
  /// **'6-digit code'**
  String get code;

  /// No description provided for @pair.
  ///
  /// In en, this message translates to:
  /// **'Pair'**
  String get pair;

  /// No description provided for @pairing.
  ///
  /// In en, this message translates to:
  /// **'Pairing…'**
  String get pairing;

  /// No description provided for @pairedWith.
  ///
  /// In en, this message translates to:
  /// **'Paired with {name}'**
  String pairedWith(String name);

  /// No description provided for @fingerprint.
  ///
  /// In en, this message translates to:
  /// **'Fingerprint'**
  String get fingerprint;

  /// No description provided for @fingerprintHelp.
  ///
  /// In en, this message translates to:
  /// **'It should match the fingerprint shown on the PC.'**
  String get fingerprintHelp;

  /// No description provided for @pairFailedUnreachable.
  ///
  /// In en, this message translates to:
  /// **'Cannot reach the PC. Check that both are on the same network and that BeepBridge is open on the PC.'**
  String get pairFailedUnreachable;

  /// No description provided for @pairFailedRefused.
  ///
  /// In en, this message translates to:
  /// **'The PC refused the pairing. Check the code, or start pairing again on the PC.'**
  String get pairFailedRefused;

  /// No description provided for @pairFailedTimeout.
  ///
  /// In en, this message translates to:
  /// **'The PC did not answer in time.'**
  String get pairFailedTimeout;

  /// No description provided for @pairFailedProtocol.
  ///
  /// In en, this message translates to:
  /// **'Pairing failed: unexpected reply from the PC.'**
  String get pairFailedProtocol;

  /// No description provided for @invalidQr.
  ///
  /// In en, this message translates to:
  /// **'This QR is not a BeepBridge pairing code.'**
  String get invalidQr;

  /// No description provided for @invalidCode.
  ///
  /// In en, this message translates to:
  /// **'The code has 6 digits.'**
  String get invalidCode;

  /// No description provided for @invalidAddress.
  ///
  /// In en, this message translates to:
  /// **'Enter the PC\'s IP address.'**
  String get invalidAddress;

  /// No description provided for @invalidPort.
  ///
  /// In en, this message translates to:
  /// **'Enter a port between 1 and 65535.'**
  String get invalidPort;

  /// No description provided for @statusOnline.
  ///
  /// In en, this message translates to:
  /// **'Connected'**
  String get statusOnline;

  /// No description provided for @statusOffline.
  ///
  /// In en, this message translates to:
  /// **'Not connected'**
  String get statusOffline;

  /// No description provided for @statusConnecting.
  ///
  /// In en, this message translates to:
  /// **'Connecting…'**
  String get statusConnecting;

  /// No description provided for @statusUnpaired.
  ///
  /// In en, this message translates to:
  /// **'Not paired any more'**
  String get statusUnpaired;

  /// No description provided for @statusIdle.
  ///
  /// In en, this message translates to:
  /// **'Idle'**
  String get statusIdle;

  /// No description provided for @pcPaused.
  ///
  /// In en, this message translates to:
  /// **'Typing is paused on the PC'**
  String get pcPaused;

  /// No description provided for @pcUnavailable.
  ///
  /// In en, this message translates to:
  /// **'The PC cannot type: {reason}'**
  String pcUnavailable(String reason);

  /// No description provided for @manualEntry.
  ///
  /// In en, this message translates to:
  /// **'Type a code'**
  String get manualEntry;

  /// No description provided for @manualEntryHint.
  ///
  /// In en, this message translates to:
  /// **'Code'**
  String get manualEntryHint;

  /// No description provided for @send.
  ///
  /// In en, this message translates to:
  /// **'Send'**
  String get send;

  /// No description provided for @torch.
  ///
  /// In en, this message translates to:
  /// **'Torch'**
  String get torch;

  /// No description provided for @lastScans.
  ///
  /// In en, this message translates to:
  /// **'Last scans'**
  String get lastScans;

  /// No description provided for @noScans.
  ///
  /// In en, this message translates to:
  /// **'Scan a code to send it to the PC.'**
  String get noScans;

  /// No description provided for @warningScanLog.
  ///
  /// In en, this message translates to:
  /// **'The PC cannot write its scan log. Scans are still typed.'**
  String get warningScanLog;

  /// No description provided for @cameraDenied.
  ///
  /// In en, this message translates to:
  /// **'Camera permission denied. Allow it in the system settings, or type codes by hand.'**
  String get cameraDenied;

  /// No description provided for @binaryRejected.
  ///
  /// In en, this message translates to:
  /// **'This code has no text and cannot be typed.'**
  String get binaryRejected;

  /// No description provided for @pendingBadge.
  ///
  /// In en, this message translates to:
  /// **'{count} pending'**
  String pendingBadge(int count);

  /// No description provided for @backlogBanner.
  ///
  /// In en, this message translates to:
  /// **'{count} scans not sent to {pc}. Nothing is typed until you send them; new scans wait behind them.'**
  String backlogBanner(int count, String pc);

  /// No description provided for @unconfirmedBanner.
  ///
  /// In en, this message translates to:
  /// **'{count} scans sent but not confirmed. Waiting for the PC to say whether they were typed.'**
  String unconfirmedBanner(int count);

  /// No description provided for @discard.
  ///
  /// In en, this message translates to:
  /// **'Discard'**
  String get discard;

  /// No description provided for @discardAll.
  ///
  /// In en, this message translates to:
  /// **'Discard unsent'**
  String get discardAll;

  /// No description provided for @discardConfirm.
  ///
  /// In en, this message translates to:
  /// **'Discard {count} unsent scans? They were never typed.'**
  String discardConfirm(int count);

  /// No description provided for @cannotDiscard.
  ///
  /// In en, this message translates to:
  /// **'Sent and not confirmed: the PC may have typed it. It cannot be discarded until the PC says what happened.'**
  String get cannotDiscard;

  /// No description provided for @pendingNotice.
  ///
  /// In en, this message translates to:
  /// **'Saved as pending — not typed ({reason}). Pending: {count}'**
  String pendingNotice(String reason, int count);

  /// No description provided for @noReplyNotice.
  ///
  /// In en, this message translates to:
  /// **'No reply from the PC — not confirmed as typed. Pending: {count}'**
  String noReplyNotice(int count);

  /// No description provided for @failedNotice.
  ///
  /// In en, this message translates to:
  /// **'Not typed: {reason}'**
  String failedNotice(String reason);

  /// No description provided for @uncertainNotice.
  ///
  /// In en, this message translates to:
  /// **'The PC cannot tell whether it was typed ({reason}). Check the target app.'**
  String uncertainNotice(String reason);

  /// No description provided for @dismiss.
  ///
  /// In en, this message translates to:
  /// **'Dismiss'**
  String get dismiss;

  /// No description provided for @stateUnsent.
  ///
  /// In en, this message translates to:
  /// **'Not sent'**
  String get stateUnsent;

  /// No description provided for @stateSent.
  ///
  /// In en, this message translates to:
  /// **'Sending'**
  String get stateSent;

  /// No description provided for @stateQueued.
  ///
  /// In en, this message translates to:
  /// **'In PC queue'**
  String get stateQueued;

  /// No description provided for @stateUnconfirmed.
  ///
  /// In en, this message translates to:
  /// **'Sent, not confirmed'**
  String get stateUnconfirmed;

  /// No description provided for @stateTyped.
  ///
  /// In en, this message translates to:
  /// **'Typed'**
  String get stateTyped;

  /// No description provided for @stateRejected.
  ///
  /// In en, this message translates to:
  /// **'Rejected'**
  String get stateRejected;

  /// No description provided for @stateFailed.
  ///
  /// In en, this message translates to:
  /// **'Failed'**
  String get stateFailed;

  /// No description provided for @stateUncertain.
  ///
  /// In en, this message translates to:
  /// **'Uncertain'**
  String get stateUncertain;

  /// No description provided for @stateDiscarded.
  ///
  /// In en, this message translates to:
  /// **'Discarded'**
  String get stateDiscarded;

  /// No description provided for @pcDetailTitle.
  ///
  /// In en, this message translates to:
  /// **'PC'**
  String get pcDetailTitle;

  /// No description provided for @localName.
  ///
  /// In en, this message translates to:
  /// **'Name on this phone'**
  String get localName;

  /// No description provided for @forgetPc.
  ///
  /// In en, this message translates to:
  /// **'Forget this PC'**
  String get forgetPc;

  /// No description provided for @forgetConfirm.
  ///
  /// In en, this message translates to:
  /// **'Forget {pc}? Its key and scans are deleted from this phone. To use it again you must pair again; remove this phone on the PC too.'**
  String forgetConfirm(String pc);

  /// No description provided for @forgetWarning.
  ///
  /// In en, this message translates to:
  /// **'{count} scans were sent and never confirmed. The PC may already have typed them.'**
  String forgetWarning(int count);

  /// No description provided for @forget.
  ///
  /// In en, this message translates to:
  /// **'Forget'**
  String get forget;

  /// No description provided for @errorNotPaired.
  ///
  /// In en, this message translates to:
  /// **'This PC no longer accepts this phone. Forget it and pair again.'**
  String get errorNotPaired;

  /// No description provided for @errorNotThePc.
  ///
  /// In en, this message translates to:
  /// **'The PC at this address is not the paired one.'**
  String get errorNotThePc;

  /// No description provided for @errorVersion.
  ///
  /// In en, this message translates to:
  /// **'The PC runs an incompatible BeepBridge version. Update both apps.'**
  String get errorVersion;

  /// No description provided for @settingsTitle.
  ///
  /// In en, this message translates to:
  /// **'Settings'**
  String get settingsTitle;

  /// No description provided for @language.
  ///
  /// In en, this message translates to:
  /// **'Language'**
  String get language;

  /// No description provided for @system.
  ///
  /// In en, this message translates to:
  /// **'System'**
  String get system;

  /// No description provided for @theme.
  ///
  /// In en, this message translates to:
  /// **'Theme'**
  String get theme;

  /// No description provided for @themeLight.
  ///
  /// In en, this message translates to:
  /// **'Light'**
  String get themeLight;

  /// No description provided for @themeDark.
  ///
  /// In en, this message translates to:
  /// **'Dark'**
  String get themeDark;

  /// No description provided for @sound.
  ///
  /// In en, this message translates to:
  /// **'Sound'**
  String get sound;

  /// No description provided for @vibration.
  ///
  /// In en, this message translates to:
  /// **'Vibration'**
  String get vibration;

  /// No description provided for @soundHelp.
  ///
  /// In en, this message translates to:
  /// **'Turning sound or vibration off silences every outcome; notices are still shown.'**
  String get soundHelp;

  /// No description provided for @keepScreenOn.
  ///
  /// In en, this message translates to:
  /// **'Keep the screen on while scanning'**
  String get keepScreenOn;

  /// No description provided for @phoneName.
  ///
  /// In en, this message translates to:
  /// **'Phone name shown on the PC'**
  String get phoneName;

  /// No description provided for @about.
  ///
  /// In en, this message translates to:
  /// **'About'**
  String get about;

  /// No description provided for @aboutVersion.
  ///
  /// In en, this message translates to:
  /// **'Version {version}'**
  String aboutVersion(String version);

  /// No description provided for @aboutLicense.
  ///
  /// In en, this message translates to:
  /// **'GPL-3.0'**
  String get aboutLicense;

  /// No description provided for @aboutCreatedBy.
  ///
  /// In en, this message translates to:
  /// **'Created by diegocancela.cc'**
  String get aboutCreatedBy;

  /// No description provided for @aboutSource.
  ///
  /// In en, this message translates to:
  /// **'Source code'**
  String get aboutSource;

  /// No description provided for @aboutThirdParty.
  ///
  /// In en, this message translates to:
  /// **'Third-party licenses'**
  String get aboutThirdParty;

  /// No description provided for @linkOpenFailed.
  ///
  /// In en, this message translates to:
  /// **'Could not open the link.'**
  String get linkOpenFailed;

  /// No description provided for @licenses.
  ///
  /// In en, this message translates to:
  /// **'Licenses'**
  String get licenses;

  /// No description provided for @reasonOffline.
  ///
  /// In en, this message translates to:
  /// **'not connected'**
  String get reasonOffline;

  /// No description provided for @reasonBacklog.
  ///
  /// In en, this message translates to:
  /// **'unsent scans waiting'**
  String get reasonBacklog;

  /// No description provided for @reasonNoReply.
  ///
  /// In en, this message translates to:
  /// **'no reply from the PC'**
  String get reasonNoReply;

  /// No description provided for @reasonPaused.
  ///
  /// In en, this message translates to:
  /// **'typing paused'**
  String get reasonPaused;

  /// No description provided for @reasonInjectionUnavailable.
  ///
  /// In en, this message translates to:
  /// **'the PC cannot type'**
  String get reasonInjectionUnavailable;

  /// No description provided for @reasonPermissionMissing.
  ///
  /// In en, this message translates to:
  /// **'permission to type missing on the PC'**
  String get reasonPermissionMissing;

  /// No description provided for @reasonScreenLocked.
  ///
  /// In en, this message translates to:
  /// **'PC screen locked'**
  String get reasonScreenLocked;

  /// No description provided for @reasonSelfFocused.
  ///
  /// In en, this message translates to:
  /// **'BeepBridge window has focus on the PC'**
  String get reasonSelfFocused;

  /// No description provided for @reasonSecureInput.
  ///
  /// In en, this message translates to:
  /// **'secure input on the PC'**
  String get reasonSecureInput;

  /// No description provided for @reasonModifiersHeld.
  ///
  /// In en, this message translates to:
  /// **'a key was held on the PC'**
  String get reasonModifiersHeld;

  /// No description provided for @reasonProfileMissing.
  ///
  /// In en, this message translates to:
  /// **'profile not found'**
  String get reasonProfileMissing;

  /// No description provided for @reasonMissingField.
  ///
  /// In en, this message translates to:
  /// **'a field is missing or not valid'**
  String get reasonMissingField;

  /// No description provided for @reasonCharset.
  ///
  /// In en, this message translates to:
  /// **'characters not allowed'**
  String get reasonCharset;

  /// No description provided for @reasonTooLong.
  ///
  /// In en, this message translates to:
  /// **'code or field too long'**
  String get reasonTooLong;

  /// No description provided for @reasonBinary.
  ///
  /// In en, this message translates to:
  /// **'binary or empty code'**
  String get reasonBinary;

  /// No description provided for @reasonQueueFull.
  ///
  /// In en, this message translates to:
  /// **'PC queue full'**
  String get reasonQueueFull;

  /// No description provided for @reasonCrashed.
  ///
  /// In en, this message translates to:
  /// **'PC closed unexpectedly'**
  String get reasonCrashed;

  /// No description provided for @reasonPurged.
  ///
  /// In en, this message translates to:
  /// **'too old to verify'**
  String get reasonPurged;

  /// No description provided for @reasonUnknown.
  ///
  /// In en, this message translates to:
  /// **'the PC never received it'**
  String get reasonUnknown;

  /// No description provided for @reasonOther.
  ///
  /// In en, this message translates to:
  /// **'other reason'**
  String get reasonOther;

  /// No description provided for @profileSection.
  ///
  /// In en, this message translates to:
  /// **'Profile'**
  String get profileSection;

  /// No description provided for @profileHelp.
  ///
  /// In en, this message translates to:
  /// **'What the PC types around each code. Profiles are edited on the PC.'**
  String get profileHelp;

  /// No description provided for @profileNeedsFields.
  ///
  /// In en, this message translates to:
  /// **'Uses a kind of field this app version cannot fill in'**
  String get profileNeedsFields;

  /// No description provided for @profileGoneNotice.
  ///
  /// In en, this message translates to:
  /// **'The PC no longer offers the profile “{name}”. Using Default.'**
  String profileGoneNotice(String name);

  /// No description provided for @modeSingle.
  ///
  /// In en, this message translates to:
  /// **'Single'**
  String get modeSingle;

  /// No description provided for @modeBurst.
  ///
  /// In en, this message translates to:
  /// **'Burst'**
  String get modeBurst;

  /// No description provided for @modeToBurst.
  ///
  /// In en, this message translates to:
  /// **'Switch to burst mode (keeps scanning)'**
  String get modeToBurst;

  /// No description provided for @modeToSingle.
  ///
  /// In en, this message translates to:
  /// **'Switch to single mode (one scan, then pause)'**
  String get modeToSingle;

  /// No description provided for @duplicateIgnored.
  ///
  /// In en, this message translates to:
  /// **'Already scanned: {code}'**
  String duplicateIgnored(String code);

  /// No description provided for @newBatch.
  ///
  /// In en, this message translates to:
  /// **'New batch'**
  String get newBatch;

  /// No description provided for @newBatchStarted.
  ///
  /// In en, this message translates to:
  /// **'Batch {n} started'**
  String newBatchStarted(int n);

  /// No description provided for @scanningSection.
  ///
  /// In en, this message translates to:
  /// **'Scanning'**
  String get scanningSection;

  /// No description provided for @defaultMode.
  ///
  /// In en, this message translates to:
  /// **'Mode when the scanner opens'**
  String get defaultMode;

  /// No description provided for @duplicateGuard.
  ///
  /// In en, this message translates to:
  /// **'Duplicate guard'**
  String get duplicateGuard;

  /// No description provided for @duplicateGuardLeaving.
  ///
  /// In en, this message translates to:
  /// **'Same code again only after it left the frame'**
  String get duplicateGuardLeaving;

  /// No description provided for @duplicateGuardBatch.
  ///
  /// In en, this message translates to:
  /// **'Each code once per batch'**
  String get duplicateGuardBatch;

  /// No description provided for @duplicateGuardCooldown.
  ///
  /// In en, this message translates to:
  /// **'Same code again after a pause'**
  String get duplicateGuardCooldown;

  /// No description provided for @duplicateCooldownSeconds.
  ///
  /// In en, this message translates to:
  /// **'Pause (seconds)'**
  String get duplicateCooldownSeconds;

  /// No description provided for @formatsTitle.
  ///
  /// In en, this message translates to:
  /// **'Barcode formats'**
  String get formatsTitle;

  /// No description provided for @formatsHelp.
  ///
  /// In en, this message translates to:
  /// **'Fewer formats mean fewer misreads. At least one stays on.'**
  String get formatsHelp;

  /// No description provided for @reasonFocusChanged.
  ///
  /// In en, this message translates to:
  /// **'the window in focus changed'**
  String get reasonFocusChanged;

  /// No description provided for @reasonTypingCut.
  ///
  /// In en, this message translates to:
  /// **'the window in focus changed or the PC\'s screen locked'**
  String get reasonTypingCut;

  /// No description provided for @reasonReleaseCancelled.
  ///
  /// In en, this message translates to:
  /// **'typing was cancelled'**
  String get reasonReleaseCancelled;

  /// No description provided for @reasonMarkedTyped.
  ///
  /// In en, this message translates to:
  /// **'marked as typed by you'**
  String get reasonMarkedTyped;

  /// No description provided for @review.
  ///
  /// In en, this message translates to:
  /// **'Review'**
  String get review;

  /// No description provided for @countdownBanner.
  ///
  /// In en, this message translates to:
  /// **'Typing {count} scans in {seconds} s into: {target}'**
  String countdownBanner(int count, int seconds, String target);

  /// No description provided for @countdownBannerNoTarget.
  ///
  /// In en, this message translates to:
  /// **'Typing {count} scans in {seconds} s into the window in focus'**
  String countdownBannerNoTarget(int count, int seconds);

  /// No description provided for @typedSummary.
  ///
  /// In en, this message translates to:
  /// **'{count} typed'**
  String typedSummary(int count);

  /// No description provided for @cannotSend.
  ///
  /// In en, this message translates to:
  /// **'Cannot send now: {reason}'**
  String cannotSend(String reason);

  /// No description provided for @pendingTitle.
  ///
  /// In en, this message translates to:
  /// **'Pending scans'**
  String get pendingTitle;

  /// No description provided for @pendingEmpty.
  ///
  /// In en, this message translates to:
  /// **'Nothing is pending.'**
  String get pendingEmpty;

  /// No description provided for @sectionBacklog.
  ///
  /// In en, this message translates to:
  /// **'Held by this phone ({count})'**
  String sectionBacklog(int count);

  /// No description provided for @backlogHelp.
  ///
  /// In en, this message translates to:
  /// **'Nothing is typed until you send it. The PC counts down first, and you can cancel.'**
  String get backlogHelp;

  /// No description provided for @sectionInFlight.
  ///
  /// In en, this message translates to:
  /// **'Waiting for the PC ({count})'**
  String sectionInFlight(int count);

  /// No description provided for @sectionUncertain.
  ///
  /// In en, this message translates to:
  /// **'May or may not be typed ({count})'**
  String sectionUncertain(int count);

  /// No description provided for @uncertainHelp.
  ///
  /// In en, this message translates to:
  /// **'The PC could not tell whether these were typed. Look at the target app: if the text is there, mark it as typed; if not, resend it as a new scan. If only part of it is there, delete that part before resending.'**
  String get uncertainHelp;

  /// No description provided for @sendAll.
  ///
  /// In en, this message translates to:
  /// **'Send all'**
  String get sendAll;

  /// No description provided for @sendSelected.
  ///
  /// In en, this message translates to:
  /// **'Send {count} selected'**
  String sendSelected(int count);

  /// No description provided for @resend.
  ///
  /// In en, this message translates to:
  /// **'Resend'**
  String get resend;

  /// No description provided for @markTyped.
  ///
  /// In en, this message translates to:
  /// **'Mark as typed'**
  String get markTyped;

  /// No description provided for @ageSeconds.
  ///
  /// In en, this message translates to:
  /// **'{n} s ago'**
  String ageSeconds(int n);

  /// No description provided for @ageMinutes.
  ///
  /// In en, this message translates to:
  /// **'{n} min ago'**
  String ageMinutes(int n);

  /// No description provided for @ageHours.
  ///
  /// In en, this message translates to:
  /// **'{n} h ago'**
  String ageHours(int n);

  /// No description provided for @graceWindow.
  ///
  /// In en, this message translates to:
  /// **'Grace window'**
  String get graceWindow;

  /// No description provided for @graceHelp.
  ///
  /// In en, this message translates to:
  /// **'After a short drop, scans held for less than this are sent again by themselves. 0 turns it off.'**
  String get graceHelp;

  /// No description provided for @seconds.
  ///
  /// In en, this message translates to:
  /// **'{n} s'**
  String seconds(int n);

  /// No description provided for @uncertainBanner.
  ///
  /// In en, this message translates to:
  /// **'{count} scans may or may not have been typed.'**
  String uncertainBanner(int count);

  /// No description provided for @batchFieldsTitle.
  ///
  /// In en, this message translates to:
  /// **'Batch {n} fields'**
  String batchFieldsTitle(int n);

  /// No description provided for @scanFieldsTitle.
  ///
  /// In en, this message translates to:
  /// **'Fields for this scan'**
  String get scanFieldsTitle;

  /// No description provided for @confirm.
  ///
  /// In en, this message translates to:
  /// **'Confirm'**
  String get confirm;

  /// No description provided for @fieldOptional.
  ///
  /// In en, this message translates to:
  /// **'{label} (optional)'**
  String fieldOptional(String label);

  /// No description provided for @fieldRequired.
  ///
  /// In en, this message translates to:
  /// **'Required'**
  String get fieldRequired;

  /// No description provided for @fieldNotNumber.
  ///
  /// In en, this message translates to:
  /// **'Enter a number, such as 12 or 12.5'**
  String get fieldNotNumber;

  /// No description provided for @fieldNotChoice.
  ///
  /// In en, this message translates to:
  /// **'Choose one of the options'**
  String get fieldNotChoice;

  /// No description provided for @fieldTooLong.
  ///
  /// In en, this message translates to:
  /// **'At most {n} characters'**
  String fieldTooLong(int n);

  /// No description provided for @fieldLast.
  ///
  /// In en, this message translates to:
  /// **'Last: {value}'**
  String fieldLast(String value);

  /// No description provided for @fieldValue.
  ///
  /// In en, this message translates to:
  /// **'{label}: {value}'**
  String fieldValue(String label, String value);

  /// No description provided for @fieldNotSet.
  ///
  /// In en, this message translates to:
  /// **'{label}: not set'**
  String fieldNotSet(String label);

  /// No description provided for @editField.
  ///
  /// In en, this message translates to:
  /// **'Edit {label}'**
  String editField(String label);

  /// No description provided for @scanDiscarded.
  ///
  /// In en, this message translates to:
  /// **'Scan discarded, nothing was sent: {code}'**
  String scanDiscarded(String code);

  /// No description provided for @scanDiscardedProfile.
  ///
  /// In en, this message translates to:
  /// **'The profile changed on the PC while its fields were being filled in. The scan of {code} was discarded and nothing was sent. Scan it again.'**
  String scanDiscardedProfile(String code);

  /// No description provided for @statePartlyTyped.
  ///
  /// In en, this message translates to:
  /// **'Typed only in part'**
  String get statePartlyTyped;

  /// No description provided for @partlyTypedNotice.
  ///
  /// In en, this message translates to:
  /// **'Only part of the scan was typed: the window in focus changed or the PC\'s screen locked. Delete what was written before you Resend it.'**
  String get partlyTypedNotice;

  /// No description provided for @partlyTypedWarning.
  ///
  /// In en, this message translates to:
  /// **'Delete what was written before pressing Resend'**
  String get partlyTypedWarning;

  /// No description provided for @partlyTypedBanner.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 scan was typed only in part.} other{{count} scans to check, some typed only in part.}}'**
  String partlyTypedBanner(int count);

  /// No description provided for @history.
  ///
  /// In en, this message translates to:
  /// **'History'**
  String get history;

  /// No description provided for @historyEmpty.
  ///
  /// In en, this message translates to:
  /// **'No scans yet'**
  String get historyEmpty;

  /// No description provided for @historyNoMatch.
  ///
  /// In en, this message translates to:
  /// **'No scan matches the filter'**
  String get historyNoMatch;

  /// No description provided for @historySearch.
  ///
  /// In en, this message translates to:
  /// **'Search code or field'**
  String get historySearch;

  /// No description provided for @allStates.
  ///
  /// In en, this message translates to:
  /// **'All states'**
  String get allStates;

  /// No description provided for @allPcs.
  ///
  /// In en, this message translates to:
  /// **'All PCs'**
  String get allPcs;

  /// No description provided for @batchTitle.
  ///
  /// In en, this message translates to:
  /// **'Batch {n}'**
  String batchTitle(int n);

  /// No description provided for @earlierScans.
  ///
  /// In en, this message translates to:
  /// **'Earlier scans'**
  String get earlierScans;

  /// No description provided for @scanCount.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 scan} other{{count} scans}}'**
  String scanCount(int count);

  /// No description provided for @currentBatch.
  ///
  /// In en, this message translates to:
  /// **'Current batch'**
  String get currentBatch;

  /// No description provided for @exportCsv.
  ///
  /// In en, this message translates to:
  /// **'Export CSV'**
  String get exportCsv;

  /// No description provided for @exportDates.
  ///
  /// In en, this message translates to:
  /// **'Export by dates'**
  String get exportDates;

  /// No description provided for @exportNothing.
  ///
  /// In en, this message translates to:
  /// **'No scans in those dates'**
  String get exportNothing;

  /// No description provided for @exportFailed.
  ///
  /// In en, this message translates to:
  /// **'The file could not be shared'**
  String get exportFailed;

  /// No description provided for @deleteBatch.
  ///
  /// In en, this message translates to:
  /// **'Delete batch'**
  String get deleteBatch;

  /// No description provided for @deleteAll.
  ///
  /// In en, this message translates to:
  /// **'Delete all history'**
  String get deleteAll;

  /// No description provided for @delete.
  ///
  /// In en, this message translates to:
  /// **'Delete'**
  String get delete;

  /// No description provided for @deleteBatchConfirm.
  ///
  /// In en, this message translates to:
  /// **'Delete this batch from the history? This cannot be undone.'**
  String get deleteBatchConfirm;

  /// No description provided for @deleteAllConfirm.
  ///
  /// In en, this message translates to:
  /// **'Delete all the history? This cannot be undone.'**
  String get deleteAllConfirm;

  /// No description provided for @deleteKeeps.
  ///
  /// In en, this message translates to:
  /// **'Pending scans and the ones you still have to check are kept. The values suggested for the fields are forgotten.'**
  String get deleteKeeps;

  /// No description provided for @deleteCurrentBatch.
  ///
  /// In en, this message translates to:
  /// **'It includes the current batch: its codes can be scanned again.'**
  String get deleteCurrentBatch;

  /// No description provided for @deletedSummary.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =0{Nothing was deleted} =1{1 scan deleted} other{{count} scans deleted}}'**
  String deletedSummary(int count);

  /// No description provided for @keptSummary.
  ///
  /// In en, this message translates to:
  /// **'{count, plural, =1{1 kept: pending or to be checked} other{{count} kept: pending or to be checked}}'**
  String keptSummary(int count);

  /// No description provided for @historySection.
  ///
  /// In en, this message translates to:
  /// **'History and export'**
  String get historySection;

  /// No description provided for @retention.
  ///
  /// In en, this message translates to:
  /// **'Keep history'**
  String get retention;

  /// No description provided for @retentionForever.
  ///
  /// In en, this message translates to:
  /// **'Until I delete it'**
  String get retentionForever;

  /// No description provided for @retentionDays.
  ///
  /// In en, this message translates to:
  /// **'{n} days'**
  String retentionDays(int n);

  /// No description provided for @retentionConfirm.
  ///
  /// In en, this message translates to:
  /// **'Scans older than {n} days are deleted now and from then on. Pending ones, the ones to check and the current batch are kept.'**
  String retentionConfirm(int n);

  /// No description provided for @csvSeparator.
  ///
  /// In en, this message translates to:
  /// **'CSV separator'**
  String get csvSeparator;

  /// No description provided for @separatorByLanguage.
  ///
  /// In en, this message translates to:
  /// **'By language'**
  String get separatorByLanguage;

  /// No description provided for @separatorComma.
  ///
  /// In en, this message translates to:
  /// **'Comma (,)'**
  String get separatorComma;

  /// No description provided for @separatorSemicolon.
  ///
  /// In en, this message translates to:
  /// **'Semicolon (;)'**
  String get separatorSemicolon;

  /// No description provided for @formulaGuard.
  ///
  /// In en, this message translates to:
  /// **'Protect against formulas'**
  String get formulaGuard;

  /// No description provided for @formulaGuardHelp.
  ///
  /// In en, this message translates to:
  /// **'Puts \' before values that start with = + - @, a similar sign or a line break, so that a spreadsheet does not run them.'**
  String get formulaGuardHelp;
}

class _LDelegate extends LocalizationsDelegate<L> {
  const _LDelegate();

  @override
  Future<L> load(Locale locale) {
    return SynchronousFuture<L>(lookupL(locale));
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'es'].contains(locale.languageCode);

  @override
  bool shouldReload(_LDelegate old) => false;
}

L lookupL(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return LEn();
    case 'es':
      return LEs();
  }

  throw FlutterError(
    'L.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
