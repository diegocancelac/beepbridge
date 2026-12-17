// Generates the three feedback sounds (SPEC §9.2) as 16-bit mono WAV files.
// They differ in pitch and rhythm, not only in volume:
//   sent:    one short high beep
//   pending: two-tone falling chime
//   failed:  low double buzz
// Run from mobile/: dart run tool/gen_sounds.dart

import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

const rate = 22050;

List<double> tone(double hz, int ms, {double amp = 0.6, bool buzz = false, bool decay = false}) {
  final n = rate * ms ~/ 1000;
  final fade = rate * 6 ~/ 1000;
  return List.generate(n, (i) {
    final t = i / rate;
    var v = sin(2 * pi * hz * t);
    if (buzz) {
      // Odd harmonics give a rough, buzzer-like timbre.
      v = v + sin(2 * pi * hz * 3 * t) / 3 + sin(2 * pi * hz * 5 * t) / 5;
      v *= 0.8;
    }
    var env = 1.0;
    if (i < fade) env = i / fade;
    if (i > n - fade) env = (n - i) / fade;
    if (decay) env *= exp(-3.0 * i / n);
    return v * amp * env;
  });
}

List<double> silence(int ms) => List.filled(rate * ms ~/ 1000, 0);

void write(String path, List<double> samples) {
  final data = ByteData(44 + samples.length * 2);
  void str(int o, String s) {
    for (var i = 0; i < s.length; i++) {
      data.setUint8(o + i, s.codeUnitAt(i));
    }
  }

  str(0, 'RIFF');
  data.setUint32(4, 36 + samples.length * 2, Endian.little);
  str(8, 'WAVE');
  str(12, 'fmt ');
  data.setUint32(16, 16, Endian.little);
  data.setUint16(20, 1, Endian.little);
  data.setUint16(22, 1, Endian.little);
  data.setUint32(24, rate, Endian.little);
  data.setUint32(28, rate * 2, Endian.little);
  data.setUint16(32, 2, Endian.little);
  data.setUint16(34, 16, Endian.little);
  str(36, 'data');
  data.setUint32(40, samples.length * 2, Endian.little);
  for (var i = 0; i < samples.length; i++) {
    data.setInt16(44 + i * 2, (samples[i].clamp(-1.0, 1.0) * 32767).round(), Endian.little);
  }
  File(path).writeAsBytesSync(data.buffer.asUint8List());
}

void main() {
  write('assets/sounds/sent.wav', tone(1900, 90));
  write('assets/sounds/pending.wav', [
    ...tone(880, 150, amp: 0.55, decay: true),
    ...silence(30),
    ...tone(587, 260, amp: 0.55, decay: true),
  ]);
  write('assets/sounds/failed.wav', [
    ...tone(170, 170, amp: 0.7, buzz: true),
    ...silence(90),
    ...tone(170, 170, amp: 0.7, buzz: true),
  ]);
}
