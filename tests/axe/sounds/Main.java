package org.anyos.test.sounds;

import android.app.Activity;
import android.content.res.AssetFileDescriptor;
import android.media.*;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;
import java.nio.*;
import java.util.*;

/** Decodes AAC as players do, encodes it as recorders do, and listens to the result. Prints SOUND_TEST and the number of failures. */
public class Main extends Activity {
    private int failures;

    private void check(String what, boolean ok) {
        if (!ok) failures++;
        Log.i("SOUND_TEST", (ok ? "ok " : "FAILED ") + what);
    }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        TextView t = new TextView(this);
        t.setText("Testing");
        setContentView(t);
        new Thread(() -> {
            try { run(); } catch (Throwable e) { failures++; Log.e("SOUND_TEST", "FAILED", e); }
            Log.i("SOUND_TEST", "SOUND_TEST failures=" + failures);
            runOnUiThread(() -> t.setText(failures == 0 ? "Passed" : failures + " failures"));
        }).start();
    }

    /** What came out of the decoder. */
    private static final class Sound {
        final List<short[]> parts = new ArrayList<>();
        int rate, channels, mask;
        long last;
        int frames() { int n = 0; for (short[] p : parts) n += p.length; return n / Math.max(channels, 1); }
        /** How loud FREQUENCY is in one channel, 1 is a full tone. In the middle of the sound, one second. */
        double tone(int channel, double frequency) {
            int all = frames(), from = all / 2 - rate / 2, at = 0;
            double sin = 0, cos = 0;
            for (short[] p : parts)
                for (int i = channel; i < p.length; i += channels, at++)
                    if (at >= from && at < from + rate) {
                        double a = 2 * Math.PI * frequency * at / rate;
                        sin += p[i] * Math.sin(a);
                        cos += p[i] * Math.cos(a);
                    }
            return Math.hypot(sin, cos) * 2 / rate / 32768;
        }
    }

    /** Decodes a file. BREAK damages one packet, MOST limits the channels, AGAIN jumps back to the start once. */
    private Sound decode(String name, int damage, int most, boolean again) throws Exception {
        MediaExtractor from = new MediaExtractor();
        if (name.startsWith("/")) from.setDataSource(name);
        else try (AssetFileDescriptor f = getAssets().openFd(name)) {
            from.setDataSource(f.getFileDescriptor(), f.getStartOffset(), f.getLength());
        }
        MediaFormat format = null;
        for (int i = 0; i < from.getTrackCount(); i++)
            if (from.getTrackFormat(i).getString(MediaFormat.KEY_MIME).startsWith("audio/")) {
                format = from.getTrackFormat(i);
                from.selectTrack(i);
            }
        if (most > 0) format.setInteger(MediaFormat.KEY_MAX_OUTPUT_CHANNEL_COUNT, most);
        MediaCodec codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME));
        if (name.equals("stereo.m4a") && damage < 0 && most == 0) check("decoder " + codec.getName(), codec.getName().contains("aac"));
        codec.configure(format, null, null, 0);
        codec.start();
        Sound s = new Sound();
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        boolean ended = false;
        int packet = 0;
        for (long until = System.nanoTime() + 20_000_000_000L; System.nanoTime() < until; ) {
            int in = ended ? -1 : codec.dequeueInputBuffer(5000);
            if (in >= 0) {
                ByteBuffer to = codec.getInputBuffer(in);
                int size = from.readSampleData(to, 0);
                if (packet++ == damage) for (int i = 0; i < size; i++) to.put(i, (byte) (i * 37));
                ended = size < 0;
                codec.queueInputBuffer(in, 0, Math.max(size, 0), Math.max(from.getSampleTime(), 0),
                        ended ? MediaCodec.BUFFER_FLAG_END_OF_STREAM : 0);
                from.advance();
            }
            int out = codec.dequeueOutputBuffer(info, 5000);
            if (out == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                MediaFormat now = codec.getOutputFormat();
                s.rate = now.getInteger(MediaFormat.KEY_SAMPLE_RATE);
                s.channels = now.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
                s.mask = now.containsKey(MediaFormat.KEY_CHANNEL_MASK) ? now.getInteger(MediaFormat.KEY_CHANNEL_MASK) : 0;
            } else if (out >= 0) {
                short[] part = new short[info.size / 2];
                codec.getOutputBuffer(out).order(ByteOrder.nativeOrder()).asShortBuffer().get(part);
                s.parts.add(part);
                if (info.size > 0) s.last = info.presentationTimeUs;
                codec.releaseOutputBuffer(out, false);
                if (again && s.parts.size() == 40) {  // As when somebody drags the slider
                    again = false;
                    codec.flush();
                    from.seekTo(0, MediaExtractor.SEEK_TO_CLOSEST_SYNC);
                    s.parts.clear();
                    ended = false;
                } else if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
            }
        }
        codec.stop();
        codec.release();
        from.release();
        Log.i("SOUND_TEST", name + ": " + s.rate + " Hz, " + s.channels + " channels, mask " + Integer.toHexString(s.mask) + ", "
                + s.frames() + " frames, last at " + s.last);
        return s;
    }
    private static boolean long6(Sound s) { return s.rate == 44100 && Math.abs(s.frames() - 6 * s.rate) < 4096; }
    private static boolean stereo(Sound s) {
        return s.channels == 2 && s.tone(0, 440) > .08 && s.tone(1, 880) > .08 && s.tone(0, 880) < .01 && s.tone(1, 440) < .01;
    }

    private void run() throws Exception {
        Sound s = decode("stereo.m4a", -1, 0, false);
        check("length", long6(s));
        check("time of the last part", s.last > 5_800_000 && s.last < 6_100_000);
        check("left and right", stereo(s) && s.mask == AudioFormat.CHANNEL_OUT_STEREO);
        s = decode("stereo.aac", -1, 0, false);
        check("without a container", long6(s) && stereo(s));
        s = decode("stereo.m4a", 30, 0, false);
        check("one damaged packet does not end the sound", long6(s) && stereo(s));
        s = decode("stereo.m4a", -1, 0, true);
        check("jump back to the start", long6(s) && stereo(s));
        s = decode("surround.m4a", -1, 0, false);
        check("six channels", long6(s) && s.channels == 6 && s.mask == AudioFormat.CHANNEL_OUT_5POINT1);
        double front = s.tone(0, 500), behind = s.tone(5, 500);
        check("in their places", front > .08 && Math.abs(behind / front - .5) < .1 && s.tone(1, 500) < .01 && s.tone(2, 500) < .01);
        s = decode("surround.m4a", -1, 2, false);
        check("six channels for two loudspeakers", long6(s) && s.channels == 2 && s.tone(0, 500) > 1.5 * s.tone(1, 500) && s.tone(1, 500) > .01);
        check("sound of a video", stereoOrMono(decode("phone.mp4", -1, 0, false)));
        play();
        for (int rate : new int[] {44100, 48000, 16000}) {
            String file = record(rate, 2, MediaCodecInfo.CodecProfileLevel.AACObjectLC);
            s = decode(file, -1, 0, false);
            check("recorded with " + rate, s.rate == rate && Math.abs(s.frames() - 3 * rate) < 4096 && stereo(s));
        }
        // An app may ask for the kind for low bit rates, the file has to say what is in it.
        s = decode(record(44100, 1, MediaCodecInfo.CodecProfileLevel.AACObjectHE), -1, 0, false);
        check("one channel", s.rate == 44100 && s.channels == 1 && s.tone(0, 440) > .2 && s.tone(0, 880) < .01);
        s = decode(record(44100, 6, MediaCodecInfo.CodecProfileLevel.AACObjectLC), -1, 0, false);
        check("six recorded channels", s.channels == 6 && s.tone(0, 440) > .2 && s.tone(1, 880) > .2 && s.tone(5, 880) > .2 && s.tone(4, 440) > .2);
    }

    /** Three seconds of 440 Hz in the first channel, 880 Hz in the second and so on, in buffers of odd sizes. */
    private String record(int rate, int channels, int kind) throws Exception {
        MediaFormat format = MediaFormat.createAudioFormat("audio/mp4a-latm", rate, channels);
        format.setInteger(MediaFormat.KEY_BIT_RATE, 64000 * channels);
        format.setInteger(MediaFormat.KEY_AAC_PROFILE, kind);
        MediaCodec codec = MediaCodec.createEncoderByType("audio/mp4a-latm");
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        codec.start();
        String file = getCacheDir() + "/" + rate + "-" + channels + ".m4a";
        MediaMuxer muxer = new MediaMuxer(file, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        int track = -1, at = 0, all = 3 * rate;
        long before = -1;
        boolean ended = false, forward = true, finished = false;
        for (long until = System.nanoTime() + 20_000_000_000L; System.nanoTime() < until; ) {
            int in = ended ? -1 : codec.dequeueInputBuffer(5000);
            if (in >= 0) {
                ShortBuffer to = codec.getInputBuffer(in).order(ByteOrder.nativeOrder()).asShortBuffer();
                int count = Math.min(Math.min(to.remaining() / channels, 700 + at % 300), all - at);
                for (int i = 0; i < count; i++)
                    for (int c = 0; c < channels; c++)
                        to.put((short) (9000 * Math.sin(2 * Math.PI * (c % 2 == 0 ? 440 : 880) * (at + i) / rate)));
                ended = at + count == all;
                codec.queueInputBuffer(in, 0, count * channels * 2, at * 1000000L / rate, ended ? MediaCodec.BUFFER_FLAG_END_OF_STREAM : 0);
                at += count;
            }
            int out = codec.dequeueOutputBuffer(info, 5000);
            if (out == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                track = muxer.addTrack(codec.getOutputFormat());
                muxer.start();
            } else if (out >= 0) {
                if (info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) {
                    forward &= info.presentationTimeUs > before;
                    before = info.presentationTimeUs;
                    muxer.writeSampleData(track, codec.getOutputBuffer(out), info);
                }
                codec.releaseOutputBuffer(out, false);
                if (finished = (info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
            }
        }
        check("times go forward up to " + before, forward && finished && Math.abs(before - 3_000_000) < 80_000);
        muxer.stop();
        muxer.release();
        codec.stop();
        codec.release();
        return file;
    }
    private static boolean stereoOrMono(Sound s) { return s.frames() > 5 * s.rate && s.tone(0, 440) > .08; }

    /** The same with Android's own player, to its end. */
    private void play() throws Exception {
        MediaPlayer p = new MediaPlayer();
        try (AssetFileDescriptor f = getAssets().openFd("stereo.m4a")) { p.setDataSource(f); }
        java.util.concurrent.CountDownLatch done = new java.util.concurrent.CountDownLatch(1);
        boolean[] failed = new boolean[1];
        p.setOnCompletionListener(x -> done.countDown());
        p.setOnErrorListener((x, what, extra) -> { failed[0] = true; done.countDown(); return true; });
        p.prepare();
        check("duration", Math.abs(p.getDuration() - 6000) < 200);
        p.start();
        check("played to the end", done.await(15, java.util.concurrent.TimeUnit.SECONDS) && !failed[0]);
        p.release();
    }
}
