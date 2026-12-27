package org.anyos.test.effects;

import android.app.Activity;
import android.media.*;
import android.media.audiofx.*;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

/** A quiet tone through the equalizer and the loudness enhancer. The visualizer measures what comes out. */
public class Main extends Activity {
    private static final int RATE = 48000;
    private volatile boolean playing = true;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        TextView text = new TextView(this);
        text.setText("Sound effects");
        setContentView(text);
        new Thread(this::test).start();
    }

    private static void say(String text) { Log.i("EFFECTS_TEST", text); }

    private void play(AudioTrack track) {
        short[] tone = new short[RATE / 10 * 2];
        for (int i = 0; i < tone.length / 2; i++)
            tone[2 * i] = tone[2 * i + 1] = (short) (2000 * Math.sin(2 * Math.PI * 1000 * i / RATE));
        track.play();
        while (playing) track.write(tone, 0, tone.length);
        track.release();
    }

    /** Loudness in hundredths of a decibel. */
    private static int level(Visualizer v) throws InterruptedException {
        Thread.sleep(700);
        Visualizer.MeasurementPeakRms m = new Visualizer.MeasurementPeakRms();
        v.getMeasurementPeakRms(m);
        return m.mRms;
    }

    private void test() {
        try {
            for (AudioEffect.Descriptor d : AudioEffect.queryEffects()) say("has " + d.name);
            AudioTrack track = new AudioTrack.Builder()
                    .setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
                    .setAudioFormat(new AudioFormat.Builder().setSampleRate(RATE).setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                    .setBufferSizeInBytes(RATE / 5 * 4).build();
            int session = track.getAudioSessionId();
            Visualizer v = new Visualizer(0);  // The whole output, behind the effects of the track.
            v.setMeasurementMode(Visualizer.MEASUREMENT_MODE_PEAK_RMS);
            v.setEnabled(true);
            new Thread(() -> play(track)).start();
            int plain = level(v);

            Equalizer equalizer = new Equalizer(0, session);
            for (short b = 0; b < equalizer.getNumberOfBands(); b++) equalizer.setBandLevel(b, equalizer.getBandLevelRange()[0]);
            equalizer.setEnabled(true);
            int lower = level(v);
            equalizer.setEnabled(false);
            int again = level(v);

            LoudnessEnhancer enhancer = new LoudnessEnhancer(session);
            enhancer.setTargetGain(1000);
            enhancer.setEnabled(true);
            int louder = level(v);
            enhancer.release();

            BassBoost bass = new BassBoost(0, session);
            bass.setStrength((short) 1000);
            Virtualizer wide = new Virtualizer(0, session);
            wide.setStrength((short) 1000);
            PresetReverb room = new PresetReverb(0, session);
            room.setPreset(PresetReverb.PRESET_LARGEHALL);
            for (AudioEffect e : new AudioEffect[] {bass, wide, room}) { e.setEnabled(true); e.release(); }
            equalizer.release();
            v.release();
            playing = false;

            say("plain " + plain + " equalizer " + lower + " off " + again + " loudness " + louder);
            boolean ok = plain > -9000 && lower < plain - 800 && Math.abs(again - plain) < 200 && louder > plain + 700;
            say(ok ? "EFFECTS_TEST_OK" : "EFFECTS_TEST_FAILED");
        } catch (Throwable e) {
            playing = false;
            Log.e("EFFECTS_TEST", "EFFECTS_TEST_FAILED", e);
        }
    }
}
