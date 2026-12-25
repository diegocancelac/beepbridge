package cc.diegocancela.beepbridge

import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            "cc.diegocancela.beepbridge/vibration",
        ).setMethodCallHandler { call, result ->
            val waveform = call.arguments as? List<*>
            if (call.method != "vibrate" || waveform == null) {
                result.notImplemented()
            } else {
                vibrate(LongArray(waveform.size) { (waveform[it] as Number).toLong() })
                result.success(null)
            }
        }
    }

    /**
     * Plays [waveform] (pauses and pulses in milliseconds, starting with a pause) once.
     *
     * The usage is always given: without one Android may take a short vibration for touch
     * feedback and drop it when touch vibration is off.
     * - API 33+: hardware feedback, meant for hardware such as a fingerprint sensor, which
     *   a camera reading a code is like. The touch vibration setting, silent mode and
     *   battery saver do not silence it.
     * - Older: communication request, which those three do not silence either. "Media" is
     *   taken for touch by Android 12, and while an "alarm" vibration runs that version
     *   ignores the next one, which would lose "pending" after "read".
     */
    @Suppress("DEPRECATION")
    private fun vibrate(waveform: LongArray) {
        val vibrator = getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator ?: return
        if (!vibrator.hasVibrator()) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            vibrator.vibrate(
                VibrationEffect.createWaveform(waveform, -1),
                VibrationAttributes.createForUsage(VibrationAttributes.USAGE_HARDWARE_FEEDBACK),
            )
            return
        }
        val usage = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_NOTIFICATION_COMMUNICATION_REQUEST)
            .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            vibrator.vibrate(VibrationEffect.createWaveform(waveform, -1), usage)
        } else {
            vibrator.vibrate(waveform, -1, usage)
        }
    }
}
