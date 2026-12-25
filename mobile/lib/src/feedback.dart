// Plays the sound and haptic of each outcome (SPEC §9.2). Visible notices are shown by
// the scanner screen and do not depend on these switches.

import 'package:audioplayers/audioplayers.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'rules.dart';
import 'settings.dart';

class FeedbackPlayer {
  FeedbackPlayer(this._settings);

  final Settings _settings;
  final Map<Sound, AudioPlayer> _players = {};

  /// Android's vibrator (MainActivity.kt): `HapticFeedback` obeys the system's touch
  /// vibration setting, and its impacts are too faint for a scanner.
  static const _vibrator = MethodChannel('cc.diegocancela.beepbridge/vibration');

  /// Pauses and pulses in milliseconds, starting with a pause. A new vibration replaces the
  /// one running, and "pending" comes right after "read": it starts at once with a pulse as
  /// long as the read one, so two pulses are felt however early it takes over.
  static const _waveforms = {
    Haptic.pulse: [0, 80],
    Haptic.twoPulses: [0, 80, 120, 80],
    Haptic.longPulse: [0, 500],
  };

  static String asset(Sound s) => switch (s) {
        Sound.sent => 'sounds/sent.wav',
        Sound.pending => 'sounds/pending.wav',
        Sound.failed => 'sounds/failed.wav',
      };

  Future<void> play(Outcome outcome) async {
    final spec = feedbackFor(outcome);
    // Sound and vibration are global switches: there is no way to keep the sent beep
    // while silencing pending or failed.
    if (_settings.vibration && spec.haptic != null) await _haptic(spec.haptic!);
    if (_settings.sound && spec.sound != null) {
      try {
        final p = _players.putIfAbsent(spec.sound!, () {
          final p = AudioPlayer()..setPlayerMode(PlayerMode.lowLatency);
          p.setAudioContext(AudioContextConfig(focus: AudioContextConfigFocus.mixWithOthers).build());
          return p;
        });
        await p.stop();
        await p.play(AssetSource(asset(spec.sound!)));
      } catch (_) {
        // No audio output: the visible notice still tells the outcome.
      }
    }
  }

  Future<void> _haptic(Haptic h) async {
    if (defaultTargetPlatform == TargetPlatform.android) {
      try {
        await _vibrator.invokeMethod<void>('vibrate', _waveforms[h]);
      } catch (_) {
        // No vibration: the sound and the visible notice still tell the outcome.
      }
      return;
    }
    switch (h) {
      case Haptic.pulse:
        await HapticFeedback.mediumImpact();
      case Haptic.twoPulses:
        await HapticFeedback.mediumImpact();
        await Future<void>.delayed(const Duration(milliseconds: 140));
        await HapticFeedback.mediumImpact();
      case Haptic.longPulse:
        await HapticFeedback.vibrate();
    }
  }

  Future<void> dispose() async {
    for (final p in _players.values) {
      await p.dispose();
    }
  }
}
