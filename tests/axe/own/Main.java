package org.anyos.test.own;

import android.app.Activity;
import android.app.DownloadManager;
import android.content.ContentUris;
import android.content.ContentValues;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import android.view.View;
import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Arrays;

/**
 * An app keeps files in the folders of the user. The runner looks for the real
 * ones in anyOS, and puts Downloads/taken.txt there before. Each start is one
 * step: the app finds out from its own storage which one it is.
 */
public class Main extends Activity {
    static final File PICTURES = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_PICTURES),
            DOWNLOAD = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            CAMERA = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DCIM);
    static int bad;

    static void check(String what, boolean good) {
        if (!good) bad++;
        Log.i("OWN_TEST", (good ? "ok " : "FAILED ") + what);
    }
    static void done(String step) { Log.i("OWN_TEST", "OWN_DONE " + step + " " + (bad == 0 ? "good" : bad + " bad")); }
    static String read(File f) throws IOException { return new String(Files.readAllBytes(f.toPath()), StandardCharsets.UTF_8); }
    static void write(File f, String text, boolean more) throws IOException {
        try (FileOutputStream out = new FileOutputStream(f, more)) { out.write(text.getBytes(StandardCharsets.UTF_8)); }
    }
    static boolean has(File folder, String name) {
        String[] all = folder.list();
        return all != null && Arrays.asList(all).contains(name);
    }
    interface Step { void run() throws Exception; }
    static boolean refused(Step s) {
        try { s.run(); return false; } catch (Exception e) { return true; }
    }

    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        View v = new View(this);
        v.setBackgroundColor(Color.WHITE);
        setContentView(v);
        new Thread(() -> {
            File state = new File(getFilesDir(), "second");
            String step = state.exists() ? "SECOND" : "FIRST";
            try { if (state.exists()) second(); else { first(); state.createNewFile(); } } catch (Throwable e) { Log.e("OWN_TEST", "stopped", e); bad++; }
            done(step);
            if (step.equals("FIRST")) startService(new Intent(this, Other.class));
        }).start();
    }

    private void first() throws Exception {
        File folder = new File(PICTURES, "Own"), f = new File(folder, "first.txt");
        check("no folder, no file", refused(() -> write(f, "x", false)) && !f.exists());
        check("folder", folder.mkdirs() && folder.isDirectory());
        write(f, "one", false);
        write(f, " two", true);
        check("written and added to", read(f).equals("one two") && f.length() == 7 && has(folder, "first.txt"));
        check("just now", Math.abs(System.currentTimeMillis() - f.lastModified()) < 120000);
        check("not made twice", !f.createNewFile() && refused(() -> Files.createFile(f.toPath())) && read(f).equals("one two"));
        try (RandomAccessFile r = new RandomAccessFile(new File(folder, "random.bin"), "rw")) {
            r.write(new byte[100000]);
            r.seek(50000);
            r.write(7);
            r.seek(49999);
            check("read and written at once", r.read() == 0 && r.read() == 7 && r.length() == 100000);
            r.setLength(1000);
        }
        check("shorter", new File(folder, "random.bin").length() == 1000);
        File old = new File(folder, "old.txt");
        write(old, "old", false);
        check("time", old.setLastModified(1600000000000L) && old.lastModified() == 1600000000000L);

        File part = new File(DOWNLOAD, "a.part"), whole = new File(DOWNLOAD, "a.pdf");
        write(whole, "before", false);
        write(part, "document", false);
        check("another name", part.renameTo(whole) && !part.exists() && read(whole).equals("document") && !has(DOWNLOAD, "a.part"));

        // Somebody else has a file of this name.
        File taken = new File(DOWNLOAD, "taken.txt");
        check("not shown", !taken.exists() && refused(() -> read(taken)) && !taken.delete());
        write(taken, "of the app", false);
        check("own one of the same name", read(taken).equals("of the app"));

        File inside = new File(getFilesDir(), "inside.txt"), outside = new File(DOWNLOAD, "moved.txt");
        write(inside, "from inside", false);
        inside.setLastModified(1600000000000L);
        check("moved to the user", inside.renameTo(outside) && !inside.exists() && read(outside).equals("from inside")
                && outside.lastModified() == 1600000000000L);
        File back = new File(getFilesDir(), "back.txt"), hidden = new File(DOWNLOAD, "hidden.txt");
        write(hidden, "back again", false);
        check("moved back", hidden.renameTo(back) && !hidden.exists() && read(back).equals("back again") && !has(DOWNLOAD, "hidden.txt"));

        File gone = new File(folder, "gone.txt");
        write(gone, "x", false);
        check("deleted", gone.delete() && !gone.exists() && !has(folder, "gone.txt") && !gone.delete());
        File tree = new File(PICTURES, "Tree/below"), other = new File(PICTURES, "Other");
        tree.mkdirs();
        write(new File(tree, "leaf.txt"), "leaf", false);
        check("whole folder", new File(PICTURES, "Tree").renameTo(other) && read(new File(other, "below/leaf.txt")).equals("leaf"));
        CAMERA.mkdirs();
        write(new File(CAMERA, "photo.txt"), "photo", false);
        write(new File(folder, "user deletes this.txt"), "x", false);
        write(new File(folder, "Ä 100%\u00a0\uD83D\uDE00.txt"), "name", false);
        check("any name", has(folder, "Ä 100%\u00a0\uD83D\uDE00.txt"));
        check("empty file", new File(folder, "empty.txt").createNewFile() && new File(folder, "empty.txt").length() == 0);
        check("not out of the folder", refused(() -> write(new File("/data/media/0/Pictures/../../../../Users/root/x"), "x", false)));
        // Files from before the update, as it leaves them: moved, and in the record.
        File before = new File(PICTURES, "Before/of-before.png");
        check("from before", before.length() > 0 && count(before) == 1 && read(new File("/data/media/downloads/7-before.txt")).startsWith("before"));
        media();
        download();
        for (int round = 0; round < 3; round++) speed();
        System.loadLibrary("own");
        int n = calls(folder.getPath());
        check("native code " + n, n == 127);
    }

    private static final Uri IMAGES = MediaStore.Images.Media.EXTERNAL_CONTENT_URI;
    /** How often pictures with this name are in the collection. */
    private int count(String name) {
        try (Cursor c = getContentResolver().query(IMAGES, new String[] {"_id", "_data", "_size"}, "_display_name=?", new String[] {name}, null)) {
            while (c.moveToNext()) Log.i("OWN_TEST", "picture " + c.getLong(0) + " " + c.getString(1) + " " + c.getLong(2));
            return c.getCount();
        }
    }
    /** The same for a file, without a question to the user. */
    private int count(File f) {
        int n = 0;
        try (Cursor c = getContentResolver().query(MediaStore.Files.getContentUri("external"), new String[] {"_size"}, "_data=?", new String[] {f.getPath()}, null)) {
            while (c.moveToNext()) if (c.getLong(0) == f.length()) n++;
        }
        return n;
    }
    private void picture(OutputStream to) throws IOException {
        try (OutputStream out = to) { Bitmap.createBitmap(60, 40, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, out); }
    }
    /** The collection has what the app puts there, and what it writes itself. */
    private void media() throws Exception {
        ContentValues v = new ContentValues();
        v.put("_display_name", "own-collection.png");
        v.put("mime_type", "image/png");
        v.put("relative_path", "Pictures/Own");
        v.put("is_pending", 1);
        Uri u = getContentResolver().insert(IMAGES, v);
        picture(getContentResolver().openOutputStream(u));
        v.clear();
        v.put("is_pending", 0);
        check("shown at last", getContentResolver().update(u, v, null, null) == 1);
        picture(new FileOutputStream(new File(CAMERA, "own-camera.png")));
        getPreferences(0).edit().putLong("id", ContentUris.parseId(u)).commit();
        try (Cursor c = getContentResolver().query(u, new String[] {"width", "_size", "_data"}, null, null, null)) {
            check("in the collection", c.moveToFirst() && c.getInt(0) == 60 && c.getLong(1) == new File(c.getString(2)).length() && c.getLong(1) > 0);
        }
    }
    /** The app is the server, too. */
    private void download() throws Exception {
        try (ServerSocket server = new ServerSocket(0, 5, InetAddress.getByName("127.0.0.1"))) {
            Thread t = new Thread(() -> {
                try {
                    while (true) try (Socket s = server.accept()) {
                        BufferedReader in = new BufferedReader(new InputStreamReader(s.getInputStream()));
                        for (String line; (line = in.readLine()) != null && !line.isEmpty();) ;
                        s.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nloaded".getBytes());
                    }
                } catch (IOException e) { /* the end */ }
            });
            t.start();
            DownloadManager m = getSystemService(DownloadManager.class);
            long id = m.enqueue(new DownloadManager.Request(Uri.parse("http://127.0.0.1:" + server.getLocalPort() + "/x"))
                    .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, "loaded.txt"));
            int state = 0;
            for (int i = 0; i < 100 && state != DownloadManager.STATUS_SUCCESSFUL && state != DownloadManager.STATUS_FAILED; i++) {
                Thread.sleep(100);
                try (Cursor c = m.query(new DownloadManager.Query().setFilterById(id))) { if (c.moveToFirst()) state = c.getInt(c.getColumnIndexOrThrow("status")); }
            }
            check("download " + state, state == DownloadManager.STATUS_SUCCESSFUL && read(new File(DOWNLOAD, "loaded.txt")).equals("loaded"));
        }
    }

    private void speed() throws Exception {
        File folder = new File(PICTURES, "Many");
        folder.mkdirs();
        String[] what = {"create", "open", "stat", "delete"};
        for (int k = 0; k < what.length; k++) {
            long[] t = new long[500];
            for (int i = 0; i < t.length; i++) {
                File f = new File(folder, "f" + i);
                long a = System.nanoTime();
                if (k == 0) try (FileOutputStream o = new FileOutputStream(f)) { o.write(new byte[4096]); }
                if (k == 1) try (FileInputStream in = new FileInputStream(f)) { in.read(); }
                if (k == 2 && f.length() != 4096) throw new IOException("length");
                if (k == 3 && !f.delete()) throw new IOException("delete");
                t[i] = System.nanoTime() - a;
            }
            long all = 0;
            for (long x : t) all += x;
            Arrays.sort(t);
            Log.i("OWN_TEST", "speed " + what[k] + " all_ms=" + all / 1000000 + " median_us=" + t[250] / 1000 + " p95_us=" + t[475] / 1000);
        }
    }

    private void second() throws Exception {
        File folder = new File(PICTURES, "Own");
        check("still there", read(new File(folder, "first.txt")).equals("one two") && read(new File(DOWNLOAD, "taken.txt")).equals("of the app"));
        check("the other one, too", read(new File(folder, "other.txt")).equals("other"));
        check("deleted by the user", !new File(folder, "user deletes this.txt").exists() && !has(folder, "user deletes this.txt"));
        check("changed by the user", read(new File(folder, "old.txt")).startsWith("new"));
        // The runner allows it. There, of-user.png is one of the user.
        Log.i("OWN_TEST", "OWN_ASK");
        check("of the user, once", count("of-user.png") == 1);
        check("of the app, once", count("own-collection.png") == 1 && count("own-camera.png") == 1);
        try (Cursor c = getContentResolver().query(ContentUris.withAppendedId(IMAGES, getPreferences(0).getLong("id", -1)), new String[] {"_display_name"}, null, null, null)) {
            check("same number as before", c.moveToFirst() && c.getString(0).equals("own-collection.png"));
        }
    }
    static native int calls(String folder);
}
