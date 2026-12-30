package org.anyos.test.media;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.media.MediaScannerConnection;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import android.util.Size;
import android.widget.TextView;
import java.io.*;
import java.util.concurrent.*;

/** What apps do with the media collection. Prints MEDIA_TEST and the number of failures. */
public class Main extends Activity {
    static native int paths(String path, long size);
    private static final Uri IMAGES = MediaStore.Images.Media.EXTERNAL_CONTENT_URI, SONGS = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI;
    private int failures;
    private ContentResolver r;

    private void check(String what, boolean ok) {
        if (!ok) failures++;
        Log.i("MEDIA_TEST", (ok ? "ok " : "FAILED ") + what);
    }
    private int count(Uri u, String where, String... args) {
        try (Cursor c = r.query(u, new String[] {"_id"}, where, args, null)) { return c.getCount(); }
    }
    private String text(Uri u, String column) {
        try (Cursor c = r.query(u, new String[] {column}, null, null, null)) { return c.moveToFirst() ? c.getString(0) : "none"; }
    }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        TextView t = new TextView(this);
        t.setText("Testing");
        setContentView(t);
        new Thread(() -> {
            try { run2(); } catch (Throwable e) { failures++; Log.e("MEDIA_TEST", "FAILED", e); }
            Log.i("MEDIA_TEST", "MEDIA_TEST failures=" + failures);
            runOnUiThread(() -> t.setText(failures == 0 ? "Passed" : failures + " failures"));
        }).start();
    }
    private void run2() throws Exception {
        r = getContentResolver();
        if (Intent.ACTION_VIEW.equals(getIntent().getAction())) { opened(getIntent().getData()); return; }
        // Save a picture as apps have done it since Android 10.
        ContentValues v = new ContentValues();
        v.put(MediaStore.Images.Media.DISPLAY_NAME, "Ein Bild.png");
        v.put(MediaStore.Images.Media.MIME_TYPE, "image/png");
        v.put(MediaStore.Images.Media.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Test");
        v.put(MediaStore.Images.Media.IS_PENDING, 1);
        Uri u = r.insert(IMAGES, v);
        check("insert", u != null && ContentUris.parseId(u) > 0);
        File user = new File("/data/media/0/anyOS");
        if (user.exists()) check("the folder of the user stays closed after a restart", !user.canWrite());
        check("small numbers stay free for lists of the app", ContentUris.parseId(u) > 1000);
        Bitmap bitmap = Bitmap.createBitmap(300, 200, Bitmap.Config.ARGB_8888);
        bitmap.eraseColor(Color.GREEN);
        try (OutputStream out = r.openOutputStream(u)) { bitmap.compress(Bitmap.CompressFormat.PNG, 100, out); }
        check("a pending picture is not listed", count(IMAGES, "_display_name=?", "Ein Bild.png") == 0);
        v.clear();
        v.put(MediaStore.Images.Media.IS_PENDING, 0);
        check("finish", r.update(u, v, null, null) == 1);
        check("listed", count(IMAGES, "_display_name=?", "Ein Bild.png") == 1);
        check("size of the picture", text(u, "width").equals("300") && text(u, "height").equals("200"));
        check("folder", text(u, "relative_path").equals("Pictures/Test/") && text(u, "bucket_display_name").equals("Test"));
        check("type", "image/png".equals(r.getType(u)));
        File f = new File(text(u, "_data"));
        check("path", f.length() == Long.parseLong(text(u, "_size")) && f.length() > 0);
        try (InputStream in = r.openInputStream(u)) { check("read", BitmapFactory.decodeStream(in).getPixel(9, 9) == Color.GREEN); }
        Bitmap small = r.loadThumbnail(u, new Size(64, 64), null);
        check("thumbnail", small.getWidth() <= 300 && small.getPixel(5, 5) == Color.GREEN);
        Uri twice = r.insert(IMAGES, values("Ein Bild.png", "image/png", "Pictures/Test"));
        check("a second one gets another name", !text(twice, "_display_name").equals("Ein Bild.png"));
        check("delete", r.delete(twice, null, null) == 1 && count(twice, null) == 0);
        v.clear();
        v.put(MediaStore.Images.Media.DISPLAY_NAME, "Neu.png");
        check("rename", r.update(u, v, null, null) == 1 && text(u, "_data").endsWith("/Test/Neu.png") && !f.exists());
        try (Cursor c = r.query(IMAGES, new String[] {"bucket_id", "count(*)"}, "1) GROUP BY (bucket_id", null, "date_added DESC LIMIT 5")) {
            check("old way to group", c.moveToFirst());
        }
        boolean outside = false;
        try { outside = r.insert(IMAGES, values("a.png", "image/png", "../../../user/0")) != null; } catch (IllegalArgumentException e) { /* right */ }
        check("nothing outside of the storage", !outside);
        // A file written by path, then announced.
        File own = new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Brief.txt");
        own.getParentFile().mkdirs();
        try (FileWriter w = new FileWriter(own)) { w.write("Hallo"); }
        CompletableFuture<Uri> scanned = new CompletableFuture<>();
        MediaScannerConnection.scanFile(this, new String[] {own.getPath()}, null, (p, x) -> scanned.complete(x));
        check("scan", scanned.get(10, TimeUnit.SECONDS) != null);
        check("downloads", count(MediaStore.Downloads.EXTERNAL_CONTENT_URI, "_display_name='Brief.txt'") == 1);
        own.delete();
        Thread.sleep(600);
        check("gone", count(MediaStore.Downloads.EXTERNAL_CONTENT_URI, "_display_name='Brief.txt'") == 0);
        check("no playlists", count(MediaStore.Audio.Playlists.EXTERNAL_CONTENT_URI, null) == 0);
        check("nothing internal", count(MediaStore.Audio.Media.INTERNAL_CONTENT_URI, null) == 0);
        r.delete(u, null, null);
        user();
    }
    /** A song the user opened with the app: players ask for its path and look it up in the collection. */
    private void opened(Uri u) throws Exception {
        String path = text(u, "_data"), name = text(u, "_display_name");
        check("an opened song has a path", path != null && path.endsWith("/" + name));
        if (path == null) return;
        check("the same path again", path.equals(text(u, "_data")));
        File f = new File(path);
        check("its size", f.length() == Long.parseLong(text(u, "_size")) && f.length() > 0);
        // One that the app has made itself stays its own. It is not a second one.
        boolean own = !path.startsWith("/data/media/0/anyOS/");
        check("only its own can be changed", f.canWrite() == own);
        check("in the collection once", count(SONGS, "_display_name=?", name) == 1);
        try (Cursor c = r.query(SONGS, new String[] {"_id", "duration", "is_pending"}, "_data=?", new String[] {path}, null)) {
            check("found by path", c.moveToFirst() && c.getLong(0) > 1000 && c.getLong(1) > 0 && c.getInt(2) == 0);
            byte[] a = new byte[4096], b = new byte[4096], d = new byte[4096];
            try (InputStream in = r.openInputStream(u); InputStream too = new FileInputStream(f); InputStream row = r.openInputStream(ContentUris.withAppendedId(SONGS, c.getLong(0)))) {
                check("same by all three ways", in.read(a) == 4096 && too.read(b) == 4096 && row.read(d) == 4096 && java.util.Arrays.equals(a, b) && java.util.Arrays.equals(a, d));
            }
        }
        if (!own) check("not deleted", !f.delete() && f.exists());
        SynchronousQueue<Bundle> answer = new SynchronousQueue<>();
        android.os.HandlerThread thread = new android.os.HandlerThread("answer");
        thread.start();
        android.os.Messenger back = new android.os.Messenger(new android.os.Handler(thread.getLooper(), m -> {
            try { answer.offer(m.getData(), 5, TimeUnit.SECONDS); } catch (InterruptedException x) { }
            return true;
        }));
        startService(new Intent(this, Other.class).putExtra("name", name).putExtra("back", back));
        Bundle b = answer.poll(20, TimeUnit.SECONDS);
        check("another process of the app", b != null && b.getInt("pid") != android.os.Process.myPid() && b.getInt("count") == 1);
        check("still there after it", f.length() > 0 && count(SONGS, "_display_name=?", name) == 1 && path.equals(text(u, "_data")));
    }
    /** Songs of the user, if the tester allows it and there are any. */
    private void user() throws Exception {
        try (Cursor c = r.query(SONGS, new String[] {"_id", "_data", "_size", "title", "album_id", "duration"}, "_data LIKE '%/anyOS/%'", null, "title")) {
            Log.i("MEDIA_TEST", "songs of the user: " + c.getCount());
            if (!c.moveToFirst()) return;
            Uri u = ContentUris.withAppendedId(SONGS, c.getLong(0));
            File f = new File(c.getString(1));
            long size = c.getLong(2);
            check("song", c.getLong(5) > 0 && size > 0 && f.length() == size && f.canRead() && !f.canWrite());
            try (InputStream in = r.openInputStream(u); InputStream too = new FileInputStream(f)) {
                byte[] a = new byte[4096], b = new byte[4096];
                check("same by address and path", in.read(a) == 4096 && too.read(b) == 4096 && java.util.Arrays.equals(a, b));
            }
            boolean written = true;
            try (OutputStream out = r.openOutputStream(u, "w")) { out.write(1); } catch (IOException e) { written = false; }
            try (OutputStream out = new FileOutputStream(f)) { out.write(1); written = true; } catch (IOException e) { /* right */ }
            check("not changed", !written && !f.delete() && r.delete(u, null, null) == 0 && f.length() == size);
            System.loadLibrary("paths");
            int n = paths(f.getPath(), size);
            check("native code " + n, n == 63);
            check("albums", count(MediaStore.Audio.Albums.EXTERNAL_CONTENT_URI, "_id=" + c.getLong(4)) == 1);
        }
    }
    private static ContentValues values(String name, String type, String folder) {
        ContentValues v = new ContentValues();
        v.put("_display_name", name);
        v.put("mime_type", type);
        v.put("relative_path", folder);
        return v;
    }
}
