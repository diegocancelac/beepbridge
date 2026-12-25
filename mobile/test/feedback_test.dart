// What the phone is asked to vibrate for each outcome (SPEC §9.2).

import 'package:beepbridge/src/feedback.dart';
import 'package:beepbridge/src/rules.dart';
import 'package:beepbridge/src/settings.dart';
import 'package:beepbridge/src/store.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

const vibration = MethodChannel('cc.diegocancela.beepbridge/vibration');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  sqfliteFfiInit();

  late Store store;
  late Settings settings;
  late FeedbackPlayer player;
  // Waveforms sent to Android, and calls to Flutter's own haptics.
  final waveforms = <List<int>>[];
  final haptics = <Object?>[];

  setUp(() async {
    store = await Store.open(factory: databaseFactoryFfi, path: inMemoryDatabasePath);
    settings = Settings(store)..sound = false;
    player = FeedbackPlayer(settings);
    waveforms.clear();
    haptics.clear();
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(vibration, (call) async {
      expect(call.method, 'vibrate');
      waveforms.add((call.arguments as List).cast<int>());
      return null;
    });
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'HapticFeedback.vibrate') haptics.add(call.arguments);
      return null;
    });
  });

  tearDown(() async {
    debugDefaultTargetPlatformOverride = null;
    final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(vibration, null);
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    await store.close();
  });

  Future<List<int>> waveform(Outcome o) async {
    waveforms.clear();
    await player.play(o);
    expect(waveforms, hasLength(1), reason: '$o is one vibration, so nothing can fall between');
    return waveforms.single;
  }

  // A waveform alternates pauses and pulses, starting with a pause.
  List<int> pulses(List<int> w) => [for (var i = 1; i < w.length; i += 2) w[i]];

  test('Android: read, pending and failed can be told apart without looking', () async {
    final read = await waveform(Outcome.captured);
    final pending = await waveform(Outcome.pending);
    final failed = await waveform(Outcome.failed);

    expect(pulses(read), hasLength(1));
    expect(pulses(pending), hasLength(2));
    expect(pulses(failed), hasLength(1));
    expect(pulses(read).single, greaterThanOrEqualTo(50), reason: 'felt with the phone in hand');
    expect(pulses(failed).single, greaterThanOrEqualTo(4 * pulses(read).single));
    expect(haptics, isEmpty, reason: 'those obey the system touch vibration setting');
  });

  test('Android: pending survives cutting off the read pulse it follows', () async {
    final read = await waveform(Outcome.captured);
    final pending = await waveform(Outcome.pending);
    // It starts at once and its first pulse is no shorter than the read one, so however early
    // it replaces that one, two pulses are left to feel.
    expect(pending.first, 0);
    expect(pulses(pending).first, greaterThanOrEqualTo(pulses(read).single));
    expect(pending[2], greaterThanOrEqualTo(100), reason: 'a gap the hand can feel');
  });

  test('the sent beep has no vibration', () async {
    await player.play(Outcome.sent);
    expect(waveforms, isEmpty);
    expect(haptics, isEmpty);
  });

  test('the Vibration setting still rules', () async {
    settings.vibration = false;
    for (final o in Outcome.values) {
      await player.play(o);
    }
    expect(waveforms, isEmpty);
    expect(haptics, isEmpty);
  });

  test('a phone that cannot vibrate is not an error', () async {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(
        vibration, (_) async => throw PlatformException(code: 'no_vibrator'));
    await player.play(Outcome.failed);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(vibration, null);
    await player.play(Outcome.failed);
  });

  test('iOS keeps the system haptics', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    await player.play(Outcome.captured);
    await player.play(Outcome.pending);
    await player.play(Outcome.failed);
    expect(waveforms, isEmpty);
    expect(haptics, [
      'HapticFeedbackType.mediumImpact',
      'HapticFeedbackType.mediumImpact',
      'HapticFeedbackType.mediumImpact',
      null,
    ]);
  });
}
