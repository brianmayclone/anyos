package org.anyos.test.uses;

import android.app.*;
import android.content.*;
import android.database.Cursor;
import android.graphics.*;
import android.media.*;
import android.net.Uri;
import android.os.*;
import android.provider.*;
import android.util.Log;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.io.FileOutputStream;
import java.util.*;
import java.util.concurrent.*;

/** Uses what many apps use, each time like the documentation shows it, and says what ends in an exception or never answers. */
public class Main extends Activity {
    interface Step { void run() throws Throwable; }
    /** Ends only when an answer has come. */
    interface Waiting { void run(CountDownLatch done) throws Throwable; }
    private int wrong, all;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(new LinearLayout(this));
        new Thread(() -> {
            try { steps(); } catch (Throwable e) { wrong++; Log.e("USES", "stopped", e); }
            Log.i("USES", all + " uses, " + (wrong == 0 ? "USES_TEST_OK" : "USES_TEST_FAILED " + wrong));
        }).start();
    }

    /** On the main thread, where apps do it. */
    private void on(String name, Step s) {
        answer(name, d -> { s.run(); d.countDown(); });
    }
    private void answer(String name, Waiting s) {
        all++;
        CountDownLatch done = new CountDownLatch(1);
        Throwable[] thrown = {null};
        runOnUiThread(() -> { try { s.run(done); } catch (Throwable e) { thrown[0] = e; done.countDown(); } });
        try {
            if (!done.await(6, TimeUnit.SECONDS)) { wrong++; Log.e("USES", "FAILS " + name + ": no answer"); return; }
        } catch (InterruptedException e) { return; }
        if (thrown[0] == null) { Log.v("USES", "fine " + name); return; }
        wrong++;
        StringBuilder at = new StringBuilder();
        for (Throwable e = thrown[0]; e != null; e = e.getCause()) {
            at.append(" | ").append(e);
            for (int i = 0; i < Math.min(4, e.getStackTrace().length); i++) at.append(" < ").append(e.getStackTrace()[i].getClassName()).append('.').append(e.getStackTrace()[i].getMethodName());
        }
        Log.e("USES", "FAILS " + name + at);
    }
    private static void check(boolean good, String what) { if (!good) throw new AssertionError(what); }

    /** Every sign of the keyboard as a key, and back. Terminals and games read the keys themselves. */
    private void keyboard() {
        on("signs of the keyboard", () -> {
            KeyCharacterMap map = KeyCharacterMap.load(KeyCharacterMap.VIRTUAL_KEYBOARD);
            StringBuilder missing = new StringBuilder();
            for (char c = ' '; c < 127; c++) {
                KeyEvent[] keys = map.getEvents(new char[] {c});
                boolean found = false;
                if (keys != null) for (KeyEvent k : keys) found |= k.getAction() == KeyEvent.ACTION_DOWN && k.getUnicodeChar() == c;
                if (!found) missing.append(c);
            }
            check(missing.length() == 0, "missing: " + missing);
            for (int i = 0; i < 10; i++)
                check(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_0 + i).getUnicodeChar() == '0' + i, "digit " + i);
        });
    }
    private void files() {
        on("the usual name of the shared files", () -> check(new File("/sdcard").getCanonicalPath()
                .equals(Environment.getExternalStorageDirectory().getCanonicalPath()), "another folder"));
    }
    private void query(String name, Uri uri) {
        on("query " + name, () -> {
            // Without the right the answer is a refusal, as on every device.
            try (Cursor c = getContentResolver().query(uri, null, null, null, null)) { check(c != null && c.getColumnIndexOrThrow("_id") >= 0, "null instead of rows"); }
            catch (SecurityException e) { }
        });
    }

    private void steps() throws Throwable {
        keyboard();
        files();
        query("contacts", ContactsContract.Contacts.CONTENT_URI);
        query("calls", CallLog.Calls.CONTENT_URI);
        query("calendar", CalendarContract.Events.CONTENT_URI);
        query("messages", Telephony.Sms.CONTENT_URI);
        query("images", MediaStore.Images.Media.EXTERNAL_CONTENT_URI);
        
        query("words", UserDictionary.Words.CONTENT_URI);
        on("settings", () -> {
            Settings.Secure.getString(getContentResolver(), Settings.Secure.ANDROID_ID);
            Settings.Global.getFloat(getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1);
            Settings.System.getInt(getContentResolver(), Settings.System.SCREEN_BRIGHTNESS, 1);
            Settings.canDrawOverlays(this);
            Settings.System.canWrite(this);
        });
        // Every device has these, so apps read them without a value to fall back to.
        on("usual settings", () -> {
            Settings.Global.getInt(getContentResolver(), Settings.Global.AUTO_TIME);
            Settings.Global.getInt(getContentResolver(), Settings.Global.AUTO_TIME_ZONE);
            for (String scale : new String[] {Settings.Global.WINDOW_ANIMATION_SCALE, Settings.Global.TRANSITION_ANIMATION_SCALE, Settings.Global.ANIMATOR_DURATION_SCALE})
                check(Settings.Global.getFloat(getContentResolver(), scale) == 1, scale);
        });
        answer("speech", d -> new android.speech.tts.TextToSpeech(this, status -> d.countDown()));
        on("speech recognition", () -> android.speech.SpeechRecognizer.isRecognitionAvailable(this));
        on("speech recognizer", () -> {
            android.speech.SpeechRecognizer r = android.speech.SpeechRecognizer.createSpeechRecognizer(this);
            r.startListening(new Intent(android.speech.RecognizerIntent.ACTION_RECOGNIZE_SPEECH));
            r.destroy();
        });
        on("ring tone", () -> {
            Ringtone r = RingtoneManager.getRingtone(this, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION));
            if (r != null) { r.play(); r.stop(); r.getTitle(this); }
            new RingtoneManager(this).getCursor();
            RingtoneManager.getActualDefaultRingtoneUri(this, RingtoneManager.TYPE_RINGTONE);
        });
        on("keep screen on", () -> getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON));
        android.os.SystemClock.sleep(500);
        on("let screen rest", () -> getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON));
        android.os.SystemClock.sleep(500);
        on("wake lock", () -> {
            android.os.PowerManager m = getSystemService(android.os.PowerManager.class);
            android.os.PowerManager.WakeLock l = m.newWakeLock(android.os.PowerManager.PARTIAL_WAKE_LOCK, "test:uses");
            l.acquire();
            check(l.isHeld(), "not held");
            l.release();
            check(!l.isHeld(), "still held");
        });
        on("shortcuts", () -> {
            android.content.pm.ShortcutManager m = getSystemService(android.content.pm.ShortcutManager.class);
            check(m.getMaxShortcutCountPerActivity() >= 4 && m.getIconMaxWidth() > 0, "no room for shortcuts");
            android.content.pm.ShortcutInfo s = new android.content.pm.ShortcutInfo.Builder(this, "one").setShortLabel("One")
                    .setIntent(new Intent(Intent.ACTION_VIEW, null, this, Main.class)).build();
            check(m.setDynamicShortcuts(java.util.List.of(s)) && m.addDynamicShortcuts(java.util.List.of(s)), "not taken");
            check(m.getDynamicShortcuts().size() == 1 && "One".equals(m.getDynamicShortcuts().get(0).getShortLabel()), "not kept");
            m.removeDynamicShortcuts(java.util.List.of("one"));
            check(m.getDynamicShortcuts().isEmpty() && !m.isRequestPinShortcutSupported(), "not removed");
        });
        on("tones", () -> {
            ToneGenerator t = new ToneGenerator(AudioManager.STREAM_MUSIC, 10);
            t.startTone(ToneGenerator.TONE_PROP_BEEP, 50);
            Thread.sleep(100);
            t.release();
        });
        on("sound pool", () -> new SoundPool.Builder().setMaxStreams(4).build().release());
        on("volume", () -> {
            AudioManager a = getSystemService(AudioManager.class);
            a.setStreamVolume(AudioManager.STREAM_MUSIC, a.getStreamMaxVolume(AudioManager.STREAM_MUSIC) / 2, 0);
            check(a.requestAudioFocus(new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).build()) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED, "no focus");
            a.getDevices(AudioManager.GET_DEVICES_ALL);
            a.playSoundEffect(AudioManager.FX_KEY_CLICK);
        });
        on("media session", () -> {
            android.media.session.MediaSession s = new android.media.session.MediaSession(this, "test");
            s.setCallback(new android.media.session.MediaSession.Callback() { });
            s.setMetadata(new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, "title").build());
            s.setPlaybackState(new android.media.session.PlaybackState.Builder().setState(3, 0, 1).setActions(4).build());
            s.setActive(true);
            check(s.getController().getMetadata() != null, "no metadata");
            s.release();
        });
        on("codecs", () -> {
            check(new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos().length > 0, "none");
            MediaCodec c = MediaCodec.createEncoderByType("audio/mp4a-latm");
            c.release();
        });
        on("vibration", () -> {
            Vibrator v = getSystemService(Vibrator.class);
            v.hasVibrator();
            v.vibrate(VibrationEffect.createOneShot(10, VibrationEffect.DEFAULT_AMPLITUDE));
            v.cancel();
            getSystemService(VibratorManager.class).getDefaultVibrator().vibrate(10);
        });
        on("key store", () -> {
            javax.crypto.KeyGenerator g = javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore");
            g.init(new android.security.keystore.KeyGenParameterSpec.Builder("uses", 3).setBlockModes("GCM").setEncryptionPaddings("NoPadding").build());
            javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding");
            c.init(1, g.generateKey());
            check(c.doFinal(new byte[10]).length == 26, "size");
        });
        on("notification", () -> {
            NotificationManager m = getSystemService(NotificationManager.class);
            m.createNotificationChannelGroup(new NotificationChannelGroup("g", "group"));
            NotificationChannel c = new NotificationChannel("c", "channel", NotificationManager.IMPORTANCE_LOW);
            c.setGroup("g");
            m.createNotificationChannel(c);
            check(m.getNotificationChannel("c") != null && m.getNotificationChannels().size() == 1, "channel");
            m.notify("tag", 1, new Notification.Builder(this, "c").setSmallIcon(android.R.drawable.star_on).setContentTitle("t").setContentText("x")
                    .setStyle(new Notification.BigTextStyle().bigText("long")).setProgress(10, 5, false)
                    .addAction(new Notification.Action.Builder(null, "do", PendingIntent.getBroadcast(this, 1, new Intent("x"), PendingIntent.FLAG_IMMUTABLE)).build()).build());
            m.getActiveNotifications();
            m.cancel("tag", 1);
        });
        on("dialogs", () -> {
            AlertDialog a = new AlertDialog.Builder(this).setTitle("t").setItems(new String[] {"a", "b"}, (x, y) -> { }).show();
            a.dismiss();
            DatePickerDialog d = new DatePickerDialog(this, null, 2026, 1, 1); d.show(); d.dismiss();
            TimePickerDialog t = new TimePickerDialog(this, null, 1, 1, true); t.show(); t.dismiss();
            ProgressDialog p = ProgressDialog.show(this, "t", "m"); p.dismiss();
            Toast.makeText(this, "toast", Toast.LENGTH_SHORT).show();
            PopupMenu m = new PopupMenu(this, getWindow().getDecorView()); m.getMenu().add("x"); m.show(); m.dismiss();
            PopupWindow w = new PopupWindow(new TextView(this), 100, 100); w.showAtLocation(getWindow().getDecorView(), 0, 0, 0); w.dismiss();
        });
        on("widgets", () -> {
            for (View v : new View[] {new CalendarView(this), new NumberPicker(this), new SeekBar(this), new RatingBar(this), new SearchView(this), new VideoView(this),
                    new Chronometer(this), new TextClock(this), new android.webkit.WebView(this), new Switch(this), new Spinner(this), new TextureView(this),
                    new MultiAutoCompleteTextView(this), new Toolbar(this), new StackView(this), new AdapterViewFlipper(this)}) {
                LinearLayout l = new LinearLayout(this); l.addView(v, 300, 300); setContentView(l);
            }
        });
        on("clipboard", () -> {
            ClipboardManager c = getSystemService(ClipboardManager.class);
            c.setPrimaryClip(ClipData.newPlainText("l", "text"));
            check("text".contentEquals(c.getPrimaryClip().getItemAt(0).getText()), "other text");
        });
        on("app widgets", () -> {
            android.appwidget.AppWidgetManager m = android.appwidget.AppWidgetManager.getInstance(this);
            check(m.getAppWidgetIds(new ComponentName(this, Main.class)).length == 0, "ids");
            m.getInstalledProviders().size();
        });
        on("jobs", () -> getSystemService(android.app.job.JobScheduler.class).getAllPendingJobs().size());
        on("places", () -> new android.location.Geocoder(this).isPresent());
        on("place names", () -> { try { new android.location.Geocoder(this).getFromLocationName("Berlin", 1); } catch (java.io.IOException e) { } });
        on("print", () -> { try { getSystemService(android.print.PrintManager.class).getPrintJobs(); } catch (NullPointerException e) { throw e; } });
        on("PDF", () -> {
            File f = new File(getCacheDir(), "a.pdf");
            android.graphics.pdf.PdfDocument d = new android.graphics.pdf.PdfDocument();
            android.graphics.pdf.PdfDocument.Page p = d.startPage(new android.graphics.pdf.PdfDocument.PageInfo.Builder(100, 100, 1).create());
            p.getCanvas().drawColor(Color.RED);
            d.finishPage(p);
            try (FileOutputStream o = new FileOutputStream(f)) { d.writeTo(o); }
            android.graphics.pdf.PdfRenderer r = new android.graphics.pdf.PdfRenderer(ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY));
            Bitmap b = Bitmap.createBitmap(10, 10, Bitmap.Config.ARGB_8888);
            r.openPage(0).render(b, null, null, 1);
            check(b.getPixel(5, 5) == Color.RED, "colour " + Integer.toHexString(b.getPixel(5, 5)));
        });
        on("pictures", () -> {
            Bitmap b = Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888);
            b.eraseColor(Color.GREEN);
            for (Bitmap.CompressFormat f : Bitmap.CompressFormat.values()) {
                java.io.ByteArrayOutputStream o = new java.io.ByteArrayOutputStream();
                check(b.compress(f, 90, o), "" + f);
                check(ImageDecoder.decodeBitmap(ImageDecoder.createSource(java.nio.ByteBuffer.wrap(o.toByteArray()))).getWidth() == 64, "read " + f);
            }
        });
        on("feature list", () -> {
            for (String f : new String[] {"android.hardware.camera.any", "android.hardware.bluetooth", "android.hardware.nfc", "android.hardware.telephony", "android.hardware.usb.host"}) getPackageManager().hasSystemFeature(f);
            getPackageManager().getInstalledPackages(0).size();
            getPackageManager().getInstalledApplications(0).size();
            getPackageManager().getSystemAvailableFeatures();
            getPackageManager().getInstallerPackageName(getPackageName());
            getPackageManager().getInstallSourceInfo(getPackageName());
            getPackageManager().getLaunchIntentForPackage(getPackageName());
            getPackageManager().getApplicationIcon(getPackageName());
        });
        on("Bluetooth, NFC, USB", () -> {
            android.bluetooth.BluetoothManager b = getSystemService(android.bluetooth.BluetoothManager.class);
            if (b != null && b.getAdapter() != null) b.getAdapter().isEnabled();
            android.nfc.NfcAdapter.getDefaultAdapter(this);
            getSystemService(android.hardware.usb.UsbManager.class).getDeviceList().size();
            getSystemService(android.hardware.usb.UsbManager.class).getAccessoryList();
        });
        answer("devices in the network", d -> {
            android.net.nsd.NsdManager n = getSystemService(android.net.nsd.NsdManager.class);
            n.discoverServices("_http._tcp", 1, new android.net.nsd.NsdManager.DiscoveryListener() {
                @Override public void onDiscoveryStarted(String t) { d.countDown(); }
                @Override public void onDiscoveryStopped(String t) { }
                @Override public void onServiceFound(android.net.nsd.NsdServiceInfo i) { }
                @Override public void onServiceLost(android.net.nsd.NsdServiceInfo i) { }
                @Override public void onStartDiscoveryFailed(String t, int e) { d.countDown(); }
                @Override public void onStopDiscoveryFailed(String t, int e) { }
            });
        });
        on("fingerprint", () -> {
            try {
                new android.hardware.biometrics.BiometricPrompt.Builder(this).setTitle("t").setNegativeButton("n", Runnable::run, (x, y) -> { }).build()
                        .authenticate(new CancellationSignal(), Runnable::run, new android.hardware.biometrics.BiometricPrompt.AuthenticationCallback() { });
            } catch (SecurityException e) { }
        });
        on("lock screen", () -> { KeyguardManager k = getSystemService(KeyguardManager.class); k.isDeviceSecure(); k.createConfirmDeviceCredentialIntent("t", "d"); });
        on("wallpaper", () -> { WallpaperManager w = WallpaperManager.getInstance(this); w.getDrawable(); w.getDesiredMinimumWidth(); w.getWallpaperColors(1); });
        on("camera list", () -> getSystemService(android.hardware.camera2.CameraManager.class).getCameraIdList());
        on("old camera", () -> { if (android.hardware.Camera.getNumberOfCameras() > 0) android.hardware.Camera.getCameraInfo(0, new android.hardware.Camera.CameraInfo()); });
        on("recorder", () -> { new MediaRecorder(this).release(); });
        on("back and window", () -> {
            getWindow().getInsetsController().hide(WindowInsets.Type.systemBars());
            getWindow().getInsetsController().show(WindowInsets.Type.systemBars());
            getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON | WindowManager.LayoutParams.FLAG_SECURE);
            getWindow().setStatusBarColor(Color.BLUE);
            setPictureInPictureParams(new PictureInPictureParams.Builder().build());
            setTaskDescription(new ActivityManager.TaskDescription("t"));
            getOnBackInvokedDispatcher();
            isInMultiWindowMode();
        });
        on("picture in picture", () -> { try { enterPictureInPictureMode(new PictureInPictureParams.Builder().build()); } catch (IllegalStateException e) { } });
        on("share", () -> startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "x"), "t")));
        for (String page : new String[] {Settings.ACTION_SETTINGS, Settings.ACTION_WIFI_SETTINGS, Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Settings.ACTION_BLUETOOTH_SETTINGS,
                Settings.ACTION_ACCESSIBILITY_SETTINGS, Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Settings.ACTION_INPUT_METHOD_SETTINGS, Settings.Panel.ACTION_VOLUME,
                AlarmClock.ACTION_SET_ALARM, AlarmClock.ACTION_SET_TIMER, "android.media.action.STILL_IMAGE_CAMERA", "android.bluetooth.adapter.action.REQUEST_ENABLE"})
            on("page " + page, () -> startActivity(new Intent(page)));
    }
}
