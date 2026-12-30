package org.anyos.axe;

import android.app.ContentProviderHolder;
import android.content.*;
import android.content.pm.ProviderInfo;
import android.content.res.AssetFileDescriptor;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.database.sqlite.SQLiteDatabase;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.ExifInterface;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.os.*;
import android.provider.MediaStore;
import android.text.TextUtils;
import android.util.Log;
import java.io.*;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;

/**
 * The media collection: pictures, music, films and downloads in the shared
 * storage of the app, which belongs to this app alone. Once the user agrees,
 * the same kinds of files of the user follow. anyOS opens each of them for the
 * app, only for reading. The table follows the files; it is only kept so that
 * a file has the same number next time.
 */
final class Gallery extends ContentProvider {
    static final String AUTHORITY = MediaStore.AUTHORITY;
    private static final File ROOT = new File("/data/media/0"), TABLE = new File("/data/media/collection.db");
    /**
     * Files of the user. An empty file stands here for each of them, for apps
     * that want a path. libaxe tells its size and asks `open` for the real one.
     */
    private static final String USER = "/data/media/0/anyOS/";
    private static native void show(String path, long size);
    private static int open(String path) {
        try { return read(path.substring(USER.length())).detachFd(); } catch (FileNotFoundException x) { return -1; }
    }
    /** Files the user has opened with the app, by the path that stands for them. */
    private static final Map<String, Documents.Entry> opened = new java.util.concurrent.ConcurrentHashMap<>();
    private static final String OPENED = USER + ".opened/";
    /** One of the user's files. Those the app was given need no further question. */
    private static ParcelFileDescriptor read(String name) throws FileNotFoundException {
        Documents.Entry e = opened.get(USER + name);
        return e != null ? Documents.open(e, "r") : Folders.read(name);
    }
    /**
     * A path for a file the user has opened with the app. As on Android it is
     * part of the collection too: players look for it there. Null if there is none.
     */
    static String path(Documents.Entry e, android.system.StructStat stat) {
        holder();
        String[] fresh = new String[1];
        String path;
        synchronized (instance) { path = instance.opened(e, stat, fresh); }
        // Reading the file takes time, and the collection must not wait for it.
        if (fresh[0] != null) instance.add(new String[] {fresh[0], "0", "" + stat.st_size, "" + stat.st_mtime}, Documents.type(e.name).startsWith("audio/") ? AUDIO : VIDEO);
        return path;
    }
    private String opened(Documents.Entry e, android.system.StructStat stat, String[] added) {
        for (Map.Entry<String, Documents.Entry> known : opened.entrySet()) if (known.getValue() == e) return known.getKey();
        if (e.name.indexOf('/') >= 0) return null;
        // Made by the app itself: it has a path and an entry already.
        walk();
        try (Cursor c = table().rawQuery("SELECT _data FROM files WHERE _data NOT LIKE '" + USER + "%' AND _display_name=? AND _size=" + stat.st_size
                + " AND date_modified=" + stat.st_mtime + " AND is_pending=0 AND is_trashed=0", new String[] {e.name})) {
            while (c.moveToNext()) if (new File(c.getString(0)).length() == stat.st_size) return c.getString(0);
        }
        String path = null;
        // Perhaps it is in the collection from the last time, with the number that the app knows.
        try (Cursor c = table().rawQuery("SELECT _data FROM files WHERE _data LIKE '" + USER + "%' AND _display_name=? AND _size=" + stat.st_size
                + " AND date_modified=" + stat.st_mtime, new String[] {e.name})) {
            while (path == null && c.moveToNext()) if (!opened.containsKey(c.getString(0))) path = c.getString(0);
        }
        boolean fresh = path == null;
        if (fresh) path = OPENED + opened.size() + "/anyOS/" + e.name;
        File f = new File(path);
        stand(f, stat.st_size, stat.st_mtime);
        lock(new File(USER));
        if (!f.isFile()) return null;
        opened.put(path, e);
        if (fresh) added[0] = path.substring(USER.length());
        else table().execSQL("UPDATE files SET is_pending=0 WHERE _data=?", new Object[] {path});
        return path;
    }
    /** Whether this file of the user is there already because the app was given it. */
    private static boolean given(String name, long size, long time) {
        for (String path : opened.keySet()) {
            File f = new File(path);
            if (path.startsWith(OPENED) && f.getName().equals(name) && f.length() == size && f.lastModified() / 1000 == time) return true;
        }
        return false;
    }
    /** Delete a folder. A link goes, not what it leads to. */
    private static void clear(File f) {
        File[] all = java.nio.file.Files.isSymbolicLink(f.toPath()) ? null : f.listFiles();
        if (all != null) {
            f.setWritable(true);
            for (File one : all) clear(one);
        }
        f.getParentFile().setWritable(true);
        f.delete();
    }
    private static final int IMAGE = 1, AUDIO = 2, VIDEO = 3;
    /**
     * Numbers up to here belong to no file. Android gives the first ones to its
     * folders, so players use small numbers for lists of their own.
     */
    private static final int RESERVED = 1000;
    private static final String[] NUMBERS = {"_size", "date_added", "date_modified", "datetaken", "bucket_id", "media_type",
            "is_pending", "is_trashed", "is_favorite", "is_download", "is_drm", "date_expires", "width", "height", "orientation",
            "duration", "bitrate", "artist_id", "album_id", "genre_id", "track", "year", "is_music", "is_ringtone", "is_alarm",
            "is_notification", "is_podcast", "is_audiobook", "is_recording", "bookmark", "isprivate", "parent", "format",
            "generation_added", "generation_modified", "group_id", "latitude", "longitude"};
    private static final String[] TEXTS = {"_display_name", "mime_type", "title", "relative_path", "bucket_display_name",
            "volume_name", "owner_package_name", "resolution", "artist", "album", "album_artist", "genre", "composer", "author",
            "writer", "description", "document_id", "instance_id", "original_document_id", "tags", "category", "language",
            "cd_track_number", "disc_number", "num_tracks", "title_key", "artist_key", "album_key", "picasa_id", "mini_thumb_magic"};
    private static final Set<String> COLUMNS = new HashSet<>(Arrays.asList("_id", "_data", "_count"));
    static {
        COLUMNS.addAll(Arrays.asList(NUMBERS));
        COLUMNS.addAll(Arrays.asList(TEXTS));
    }
    private static Gallery instance;
    private SQLiteDatabase table;
    private long walked;

    static ProviderInfo info() {
        ProviderInfo info = Folders.info();
        info.authority = AUTHORITY;
        info.name = "org.anyos.axe.Gallery";
        info.readPermission = info.writePermission = null;
        return info;
    }
    static synchronized ContentProviderHolder holder() {
        ProviderInfo info = info();
        if (instance == null) {
            instance = new Gallery();
            instance.attachInfo(android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
        }
        ContentProviderHolder h = new ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }
    @Override public boolean onCreate() { return true; }

    private SQLiteDatabase table() {
        if (table != null) return table;
        StringBuilder s = new StringBuilder("CREATE TABLE IF NOT EXISTS files (_id INTEGER PRIMARY KEY AUTOINCREMENT, _data TEXT UNIQUE");
        for (String c : NUMBERS) s.append(", ").append(c).append(" INTEGER");
        for (String c : TEXTS) s.append(", ").append(c).append(" TEXT");
        try {
            table = SQLiteDatabase.openOrCreateDatabase(TABLE, null);
            table.execSQL(s + ")");
            reserve(table);
            // Until the user agrees again, those of the last time are out of reach.
            table.execSQL("UPDATE files SET is_pending=1 WHERE _data LIKE '" + USER + "%'");
            // Those the app was given are gone.
            table.execSQL("DELETE FROM files WHERE _data LIKE '" + OPENED + "%'");
            if (new File(OPENED).exists()) {
                clear(new File(OPENED));
                lock(new File(USER));
            }
        } catch (android.database.sqlite.SQLiteException e) {
            Log.w("AXE", "AXE_MEDIA " + e);
            if (table != null) table.close();
            SQLiteDatabase.deleteDatabase(TABLE);
            table = SQLiteDatabase.openOrCreateDatabase(TABLE, null);
            table.execSQL(s + ")");
            reserve(table);
        }
        return table;
    }
    /** Move the files behind the reserved numbers, once for each table. */
    private static void reserve(SQLiteDatabase t) {
        t.beginTransaction();
        try {
            if (t.getVersion() == 0) {
                // Over negative numbers, so that no two files ever share one.
                t.execSQL("UPDATE files SET _id=-_id-" + RESERVED);
                t.execSQL("UPDATE files SET _id=-_id");
                t.execSQL("UPDATE sqlite_sequence SET seq=seq+" + RESERVED + " WHERE name='files'");
                t.execSQL("INSERT INTO sqlite_sequence(name, seq) SELECT 'files', " + RESERVED
                        + " WHERE NOT EXISTS (SELECT 1 FROM sqlite_sequence WHERE name='files')");
                t.setVersion(1);
            }
            t.setTransactionSuccessful();
        } finally {
            t.endTransaction();
        }
    }

    // --- Files to rows ------------------------------------------------------
    /** Bring the table up to date with the storage. */
    private void walk() {
        if (SystemClock.uptimeMillis() - walked < 500 && walked != 0) return;
        Map<String, long[]> known = new HashMap<>();
        try (Cursor c = table().rawQuery("SELECT _data, _id, _size, date_modified, is_pending FROM files WHERE _data NOT LIKE '" + USER + "%'", null)) {
            while (c.moveToNext()) known.put(c.getString(0), new long[] {c.getLong(1), c.getLong(2), c.getLong(3), c.getLong(4)});
        }
        table.beginTransaction();
        try {
            walk(ROOT, false, known, 0);
            for (long[] gone : known.values()) table.delete("files", "_id=" + gone[0], null);
            table.setTransactionSuccessful();
        } finally {
            table.endTransaction();
        }
        walked = SystemClock.uptimeMillis();
    }
    private void walk(File dir, boolean hidden, Map<String, long[]> known, int depth) {
        File[] all = dir.listFiles();
        if (all == null || depth > 24) return;
        hidden |= new File(dir, MediaStore.MEDIA_IGNORE_FILENAME).exists();
        for (File f : all) {
            boolean dot = f.getName().startsWith(".");
            if (f.isDirectory()) {
                if (depth == 1 && dir.getName().equals("Android") || (f.getPath() + "/").equals(USER)) continue;
                walk(f, hidden || dot, known, depth + 1);
            } else {
                long[] k = known.remove(f.getPath());
                if (k == null || k[3] == 0 && (k[1] != f.length() || k[2] != f.lastModified() / 1000)) scan(f, hidden || dot, k == null ? 0 : k[0]);
            }
        }
    }
    private static boolean hidden(File f) {
        for (File d = f; d != null && !d.equals(ROOT); d = d.getParentFile())
            if (d.getName().startsWith(".") || new File(d.getParentFile(), MediaStore.MEDIA_IGNORE_FILENAME).exists()) return true;
        return false;
    }
    /** Read what a file says about itself. */
    private long scan(File f, boolean hidden, long id) {
        ContentValues v = place(f);
        String mime = MimeType.of(f.getName());
        int kind = hidden ? 0 : mime.startsWith("image/") ? IMAGE : mime.startsWith("audio/") ? AUDIO : mime.startsWith("video/") ? VIDEO : 0;
        long now = System.currentTimeMillis() / 1000;
        v.put("mime_type", mime);
        v.put("media_type", kind);
        v.put("_size", f.length());
        v.put("date_modified", f.lastModified() / 1000);
        v.put("generation_modified", now);
        if (kind == IMAGE) v.put("datetaken", f.lastModified());
        try {
            if (f.length() == 0) { /* It says nothing yet. */ }
            else if (kind != 0) try (ParcelFileDescriptor fd = ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY)) { content(fd, f, v, kind); }
        } catch (IOException | RuntimeException e) {
            Log.i("AXE", "AXE_MEDIA " + mime + " " + e);
        }
        if (id != 0) {
            table().update("files", v, "_id=" + id, null);
            return id;
        }
        v.put("date_added", now);
        v.put("generation_added", now);
        v.put("is_pending", 0);
        v.put("is_trashed", 0);
        v.put("is_favorite", 0);
        v.put("is_drm", 0);
        v.put("owner_package_name", Packages.app.packageName);
        return table().insertWithOnConflict("files", null, v, SQLiteDatabase.CONFLICT_REPLACE);
    }
    // --- Files of the user ------------------------------------------------------
    private static final String[] KINDS = {"", "images", "audio", "video"};
    private static final String[] RIGHTS = {"", "READ_MEDIA_IMAGES", "READ_MEDIA_AUDIO", "READ_MEDIA_VIDEO"};
    private final CompletableFuture<?>[] asked = new CompletableFuture<?>[KINDS.length];

    /** What the app looks for: a kind of media, or any files with a condition that is about media. */
    private void library(String kind, String condition) {
        if (!kind.equals("file")) library(Math.max(Arrays.asList(KINDS).indexOf(kind), 0));
        else {
            String c = condition.toLowerCase(Locale.ROOT);
            if (c.contains(".jpg") || c.contains("image/")) library(IMAGE);
            if (c.contains(".mp4") || c.contains("video/")) library(VIDEO);
            if (c.contains(".mp3") || c.contains("audio/")) library(AUDIO);
        }
    }
    /** The app looks for a kind of media: ask the user for theirs, once. */
    private void library(int kind) {
        if (kind == 0 || !Packages.granted.contains("android.permission." + RIGHTS[kind])
                && !Packages.granted.contains("android.permission.READ_EXTERNAL_STORAGE")) return;
        CompletableFuture<?> done;
        synchronized (asked) {
            if (asked[kind] == null) asked[kind] = CompletableFuture.runAsync(() -> fetch(kind), r -> new Thread(r, "axe-library").start());
            done = asked[kind];
        }
        // The window has to go on. It hears of the files as of all that change later.
        if (Looper.myLooper() == Looper.getMainLooper()) return;
        try { done.get(); } catch (InterruptedException e) { Thread.currentThread().interrupt(); } catch (ExecutionException e) { Log.w("AXE", "AXE_MEDIA " + e); }
    }
    private void fetch(int kind) {
        String[] lines;
        try {
            lines = Folders.library(KINDS[kind]);
        } catch (FileNotFoundException e) {
            Log.i("AXE", "AXE_MEDIA_REFUSED " + KINDS[kind]);
            lines = new String[0];
        }
        List<String[]> fresh = new ArrayList<>();
        synchronized (this) {
            Map<String, long[]> known = new HashMap<>();
            try (Cursor c = table().rawQuery("SELECT _data, _id, _size, date_modified FROM files WHERE media_type=" + kind + " AND _data LIKE '" + USER + "%'", null)) {
                while (c.moveToNext()) known.put(c.getString(0), new long[] {c.getLong(1), c.getLong(2), c.getLong(3)});
            }
            table.beginTransaction();
            try {
                for (String line : lines) {
                    String[] e = line.split("\u001f");
                    if (e.length != 4) continue;
                    long[] k = known.remove(USER + e[0]);
                    if (k == null && given(new File(e[0]).getName(), Long.parseLong(e[2]), Long.parseLong(e[3]))) continue;
                    stand(new File(USER + e[0]), Long.parseLong(e[2]), Long.parseLong(e[3]));
                    if (k != null && k[1] == Long.parseLong(e[2]) && k[2] == Long.parseLong(e[3])) table.execSQL("UPDATE files SET is_pending=0 WHERE _id=" + k[0]);
                    else fresh.add(e);
                }
                known.keySet().removeAll(opened.keySet());
                for (Map.Entry<String, long[]> gone : known.entrySet()) {
                    table.delete("files", "_id=" + gone.getValue()[0], null);
                    File f = new File(gone.getKey());
                    show(gone.getKey(), -1);
                    f.getParentFile().setWritable(true);
                    f.delete();
                }
                table.setTransactionSuccessful();
            } finally {
                table.endTransaction();
                lock(new File(USER));
            }
        }
        // Many new files take time to read. The rest follows while the app already shows the first.
        int now = Math.min(fresh.size(), 100);
        for (String[] e : fresh.subList(0, now)) add(e, kind);
        List<String[]> rest = fresh.subList(now, fresh.size());
        new Thread(() -> {
            int n = 0;
            for (String[] e : rest) {
                add(e, kind);
                if (++n % 200 == 0) announce(kind);
            }
            announce(kind);
        }, "axe-library").start();
    }
    /** Let a file stand for one of the user. */
    private static void stand(File f, long size, long time) {
        if (f.lastModified() / 1000 != time) {
            for (File d = f.getParentFile(); !d.equals(ROOT); d = d.getParentFile()) d.setWritable(true);
            f.getParentFile().mkdirs();
            show(f.getPath(), -1);  // Else it cannot be created: nobody writes to a file of the user.
            try { f.createNewFile(); } catch (IOException e) { Log.i("AXE", "AXE_MEDIA " + e); }
            f.setLastModified(time * 1000);
        }
        show(f.getPath(), size);
    }
    /** An app cannot delete a file of the user, so it shall not look as if it could. */
    private static void lock(File dir) {
        File[] all = dir.listFiles();
        if (all == null) return;
        for (File f : all) if (f.isDirectory() && !java.nio.file.Files.isSymbolicLink(f.toPath())) lock(f);
        dir.setWritable(false);
    }
    private void announce(int kind) {
        getContext().getContentResolver().notifyChange(Uri.parse("content://media/external/" + KINDS[kind] + "/media"), null);
    }
    private void add(String[] e, int kind) {
        File f = new File(USER + e[0]);
        ContentValues v = place(f);
        long time = Long.parseLong(e[3]);
        v.put("mime_type", MimeType.of(f.getName()));
        v.put("media_type", kind);
        v.put("_size", Long.parseLong(e[2]));
        v.put("date_modified", time);
        v.put("date_added", time);
        v.put("datetaken", time * 1000);
        v.put("generation_added", time);
        v.put("generation_modified", time);
        for (String no : new String[] {"is_pending", "is_trashed", "is_favorite", "is_drm"}) v.put(no, 0);
        try (ParcelFileDescriptor fd = read(e[0])) {
            content(fd, f, v, kind);
        } catch (IOException | RuntimeException x) {
            Log.i("AXE", "AXE_MEDIA " + v.getAsString("mime_type") + " " + x);
        }
        synchronized (this) { table().insertWithOnConflict("files", null, v, SQLiteDatabase.CONFLICT_REPLACE); }
    }

    /** What follows from the name and the folder. */
    private static ContentValues place(File f) {
        ContentValues v = new ContentValues();
        String name = f.getName(), dir = f.getParent();
        int dot = name.lastIndexOf('.');
        String relative = dir.equals(ROOT.getPath()) ? "/" : dir.substring(ROOT.getPath().length() + 1) + "/";
        v.put("_data", f.getPath());
        v.put("_display_name", name);
        v.put("title", dot > 0 ? name.substring(0, dot) : name);
        v.put("relative_path", relative);
        v.put("bucket_id", dir.toLowerCase(Locale.ROOT).hashCode());
        v.put("bucket_display_name", relative.equals("/") ? null : f.getParentFile().getName());
        v.put("volume_name", MediaStore.VOLUME_EXTERNAL_PRIMARY);
        v.put("is_download", relative.startsWith("Download/") ? 1 : 0);
        return v;
    }
    private static void content(ParcelFileDescriptor fd, File f, ContentValues v, int kind) throws IOException {
        if (kind == IMAGE) picture(fd.getFileDescriptor(), v);
        else sound(fd.getFileDescriptor(), f, v, kind);
    }
    private static void picture(FileDescriptor f, ContentValues v) throws IOException {
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeFileDescriptor(f, null, o);
        if (o.outWidth > 0) {
            v.put("width", o.outWidth);
            v.put("height", o.outHeight);
            v.put("resolution", o.outWidth + "\u00d7" + o.outHeight);
        }
        try { android.system.Os.lseek(f, 0, android.system.OsConstants.SEEK_SET); } catch (android.system.ErrnoException e) { throw new IOException(e); }
        ExifInterface e = new ExifInterface(f);
        int turn = e.getAttributeInt(ExifInterface.TAG_ORIENTATION, 0);
        v.put("orientation", turn == ExifInterface.ORIENTATION_ROTATE_90 ? 90 : turn == ExifInterface.ORIENTATION_ROTATE_180 ? 180
                : turn == ExifInterface.ORIENTATION_ROTATE_270 ? 270 : 0);
        long taken = e.getDateTimeOriginal();
        if (taken > 0) v.put("datetaken", taken);
    }
    private static void sound(FileDescriptor fd, File f, ContentValues v, int kind) throws IOException {
        String path = v.getAsString("relative_path");
        boolean ring = path.contains("Ringtones/"), alarm = path.contains("Alarms/"), note = path.contains("Notifications/"),
                pod = path.contains("Podcasts/"), book = path.contains("Audiobooks/"), own = path.contains("Recordings/");
        if (kind == AUDIO) {
            v.put("is_ringtone", ring ? 1 : 0);
            v.put("is_alarm", alarm ? 1 : 0);
            v.put("is_notification", note ? 1 : 0);
            v.put("is_podcast", pod ? 1 : 0);
            v.put("is_audiobook", book ? 1 : 0);
            v.put("is_recording", own ? 1 : 0);
            v.put("is_music", ring || alarm || note || pod || book || own ? 0 : 1);
            v.put("artist", MediaStore.UNKNOWN_STRING);
        }
        v.put("album", v.getAsString("bucket_display_name"));
        MediaMetadataRetriever r = new MediaMetadataRetriever();
        try {
            r.setDataSource(fd);
            Object[] what = {"title", MediaMetadataRetriever.METADATA_KEY_TITLE, "artist", MediaMetadataRetriever.METADATA_KEY_ARTIST,
                    "album", MediaMetadataRetriever.METADATA_KEY_ALBUM, "album_artist", MediaMetadataRetriever.METADATA_KEY_ALBUMARTIST,
                    "genre", MediaMetadataRetriever.METADATA_KEY_GENRE, "composer", MediaMetadataRetriever.METADATA_KEY_COMPOSER,
                    "author", MediaMetadataRetriever.METADATA_KEY_AUTHOR, "writer", MediaMetadataRetriever.METADATA_KEY_WRITER,
                    "cd_track_number", MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER, "disc_number", MediaMetadataRetriever.METADATA_KEY_DISC_NUMBER,
                    "num_tracks", MediaMetadataRetriever.METADATA_KEY_NUM_TRACKS, "duration", MediaMetadataRetriever.METADATA_KEY_DURATION,
                    "bitrate", MediaMetadataRetriever.METADATA_KEY_BITRATE, "year", MediaMetadataRetriever.METADATA_KEY_YEAR};
            for (int i = 0; i < what.length; i += 2) {
                String s = r.extractMetadata((Integer) what[i + 1]);
                if (!TextUtils.isEmpty(s)) v.put((String) what[i], s);
            }
            // "3/12" of the first disc is 1003.
            int track = number(v.getAsString("cd_track_number")), disc = number(v.getAsString("disc_number"));
            if (track > 0) v.put("track", disc * 1000 + track);
            if (kind == VIDEO) {
                int w = number(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)), h = number(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT));
                v.put("width", w);
                v.put("height", h);
                v.put("resolution", w + "\u00d7" + h);
                v.put("orientation", number(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)));
                if (!v.containsKey("datetaken")) v.put("datetaken", f.lastModified());
            }
        } finally {
            r.release();
        }
        String artist = v.getAsString("artist"), album = v.getAsString("album");
        v.put("artist_id", id(artist));
        v.put("album_id", id(album + "\n" + (v.containsKey("album_artist") ? v.getAsString("album_artist") : f.getParent())));
        v.put("artist_key", artist);
        v.put("album_key", album);
        v.put("title_key", v.getAsString("title"));
        if (v.containsKey("genre")) v.put("genre_id", id(v.getAsString("genre")));
    }
    private static long id(String s) { return s == null ? 0 : s.toLowerCase(Locale.ROOT).hashCode() & 0x7fffffffL; }
    private static int number(String s) {
        int n = 0;
        for (int i = 0; s != null && i < s.length() && i < 6 && Character.isDigit(s.charAt(i)); i++) n = n * 10 + s.charAt(i) - '0';
        return n;
    }
    private static final class MimeType {
        static String of(String name) {
            String m = android.media.MediaFile.getMimeTypeForFile(name);
            return m == null ? "application/octet-stream" : m;
        }
    }

    // --- Addresses ------------------------------------------------------------
    /** One address: `content://media/external/images/media/5`. */
    private static final class Place {
        String kind = "file", from = "files", where = "1", folder = Environment.DIRECTORY_DOWNLOADS;
        long id = -1;
        boolean nothing;
        Place(Uri u) {
            List<String> p = u.getPathSegments();
            nothing = p.isEmpty() || !p.get(0).startsWith(MediaStore.VOLUME_EXTERNAL);
            String a = p.size() > 1 ? p.get(1) : "", b = p.size() > 2 ? p.get(2) : "";
            boolean media = b.equals("media") || b.isEmpty();
            int at = 3;
            switch (a) {
                case "images": of(IMAGE, Environment.DIRECTORY_PICTURES); nothing |= !media; break;
                case "video": of(VIDEO, Environment.DIRECTORY_MOVIES); nothing |= !media; break;
                case "downloads": where = "is_download=1"; at = 2; break;
                case "file": at = 2; break;
                case "audio": of(AUDIO, Environment.DIRECTORY_MUSIC); if (!media) at = sound(b, p); break;
                default: nothing = true;
            }
            if (p.size() > at) try { id = Long.parseLong(p.get(at)); } catch (NumberFormatException e) { nothing = true; }
        }
        private void of(int type, String dir) { kind = "media"; where = "media_type=" + type; folder = dir; }
        private int sound(String b, List<String> p) {
            String more = p.size() > 4 ? p.get(4) : "";
            String songs = " FROM files WHERE media_type=2 AND is_pending=0 AND is_trashed=0";
            kind = b;
            where = "1";
            switch (b) {
                case "albumart":
                case "albums":
                    from = "(SELECT album_id AS _id, album_id, album, album_key, artist, artist_id, artist_key, count(*) AS numsongs,"
                            + " count(*) AS numsongs_by_artist, min(year) AS minyear, max(year) AS maxyear, NULL AS album_art" + songs + " GROUP BY album_id)";
                    return 3;
                case "artists":
                    if (more.equals("albums")) {
                        kind = "albums";
                        sound("albums", Collections.<String>emptyList());
                        where = "artist_id=" + number(p.get(3));
                        return 5;
                    }
                    from = "(SELECT artist_id AS _id, artist, artist_key, count(DISTINCT album_id) AS number_of_albums, count(*) AS number_of_tracks"
                            + songs + " GROUP BY artist_id)";
                    return 3;
                case "genres":
                    if (more.equals("members")) {
                        kind = "media";
                        from = "(SELECT *, _id AS audio_id FROM files)";
                        where = "media_type=2 AND genre_id=" + number(p.get(3));
                        return 5;
                    }
                    from = "(SELECT genre_id AS _id, genre AS name" + songs + " AND genre_id IS NOT NULL GROUP BY genre_id)";
                    return 3;
                default:  // There are no playlists.
                    nothing = true;
                    return 3;
            }
        }
        private static long number(String s) { try { return Long.parseLong(s); } catch (NumberFormatException e) { return -1; } }
        /** Whether a table made of the files has this column. */
        boolean has(String column) { return java.util.regex.Pattern.compile("(AS|,) " + column + "[, )]").matcher(from.replaceAll("SELECT ", "SELECT , ")).find(); }
        boolean files() { return kind.equals("media") || kind.equals("file"); }
        /** Condition for the rows of this address, before the one of the app. */
        String rows() { return id < 0 ? where : where + " AND _id=" + id; }
    }
    private static String and(String mine, String app) { return TextUtils.isEmpty(app) ? mine : mine + " AND (" + app + ")"; }

    @Override public String getType(Uri u) {
        Place p = new Place(u);
        if (p.id >= 0 && p.files()) try (Cursor c = rows(p, "mime_type", null, null)) { if (c.moveToFirst()) return c.getString(0); }
        String end = u.getPathSegments().size() > 1 ? u.getPathSegments().get(1) : "";
        return end.equals("images") ? "vnd.android.cursor.dir/image" : end.equals("video") ? "vnd.android.cursor.dir/video"
                : end.equals("audio") ? "vnd.android.cursor.dir/audio" : null;
    }
    private synchronized Cursor rows(Place p, String columns, String selection, String[] args) {
        return table().rawQuery("SELECT " + columns + " FROM " + p.from + " WHERE " + and(p.rows(), selection), args);
    }

    // --- Requests of the app ----------------------------------------------------
    @Override public Cursor query(Uri u, String[] columns, String selection, String[] args, String sort) {
        return query(u, columns, ContentResolver.createSqlQueryBundle(selection, args, sort), null);
    }
    @Override public Cursor query(Uri u, String[] columns, Bundle q, CancellationSignal signal) {
        // Before the lock: others go on while the user thinks about it.
        if (u.getPathSegments().size() > 1 && u.getPathSegments().get(0).startsWith(MediaStore.VOLUME_EXTERNAL) && !own(u))
            library(u.getPathSegments().get(1), q == null ? "" : q.getString(ContentResolver.QUERY_ARG_SQL_SELECTION, "") + Arrays.toString(q.getStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS)));
        return find(u, columns, q == null ? Bundle.EMPTY : q, signal);
    }
    /** The address of one file which the app has itself. That is no reason to ask for those of the user. */
    private synchronized boolean own(Uri u) {
        Place p = new Place(u);
        return !p.nothing && p.id >= 0 && p.files() && !found(p, null, null).isEmpty();
    }
    private synchronized Cursor find(Uri u, String[] columns, Bundle q, CancellationSignal signal) {
        String first = u.getPathSegments().isEmpty() ? "" : u.getLastPathSegment();
        if (first.equals("version") || first.equals("fs_id")) {
            MatrixCursor c = new MatrixCursor(new String[] {first});
            // A new version tells apps to forget the numbers they know.
            c.addRow(new Object[] {first.equals("version") ? 2 : 1});
            return c;
        }
        Place p = new Place(u);
        if (p.nothing) return new MatrixCursor(columns == null ? new String[] {"_id"} : columns);
        walk();
        StringBuilder s = new StringBuilder("SELECT ");
        if (columns == null || columns.length == 0) s.append("*");
        else for (int i = 0; i < columns.length; i++) {
            if (i > 0) s.append(", ");
            String c = columns[i];
            // Newer or rare columns are empty instead of an error.
            if (c.matches("[a-z_]+") && !c.equals("_count") && !(p.files() && COLUMNS.contains(c)) && !p.has(c)) s.append("NULL AS ");
            else if (c.equals("_count")) c = "count(*) AS _count";
            s.append(c);
        }
        String where = p.rows();
        if (p.files() && p.id < 0) {
            where = state(where, q, MediaStore.QUERY_ARG_MATCH_PENDING, "is_pending", "1".equals(u.getQueryParameter(MediaStore.PARAM_INCLUDE_PENDING)));
            where = state(where, q, MediaStore.QUERY_ARG_MATCH_TRASHED, "is_trashed", false);
            where = state(where, q, MediaStore.QUERY_ARG_MATCH_FAVORITE, "is_favorite", true);
        }
        s.append(" FROM ").append(p.from).append(" WHERE ").append(and(where, q.getString(ContentResolver.QUERY_ARG_SQL_SELECTION)));
        add(s, " GROUP BY ", q.getString(ContentResolver.QUERY_ARG_SQL_GROUP_BY), q.getStringArray(ContentResolver.QUERY_ARG_GROUP_COLUMNS), "");
        add(s, " HAVING ", q.getString(ContentResolver.QUERY_ARG_SQL_HAVING), null, "");
        add(s, " ORDER BY ", q.getString(ContentResolver.QUERY_ARG_SQL_SORT_ORDER), q.getStringArray(ContentResolver.QUERY_ARG_SORT_COLUMNS),
                q.getInt(ContentResolver.QUERY_ARG_SORT_DIRECTION) == ContentResolver.QUERY_SORT_DIRECTION_DESCENDING ? " DESC" : "");
        String limit = q.getString(ContentResolver.QUERY_ARG_SQL_LIMIT);
        if (limit == null) limit = u.getQueryParameter(MediaStore.PARAM_LIMIT);
        if (limit == null && (q.containsKey(ContentResolver.QUERY_ARG_LIMIT) || q.containsKey(ContentResolver.QUERY_ARG_OFFSET)))
            limit = q.getInt(ContentResolver.QUERY_ARG_OFFSET) + "," + q.getInt(ContentResolver.QUERY_ARG_LIMIT, -1);
        add(s, " LIMIT ", limit, null, "");
        Cursor c = table().rawQuery(s.toString(), q.getStringArray(ContentResolver.QUERY_ARG_SQL_SELECTION_ARGS), signal);
        c.setNotificationUri(getContext().getContentResolver(), u);
        return c;
    }
    private static String state(String where, Bundle q, String argument, String column, boolean all) {
        int match = q.getInt(argument, MediaStore.MATCH_DEFAULT);
        if (match == MediaStore.MATCH_INCLUDE || match == MediaStore.MATCH_DEFAULT && all) return where;
        return where + " AND " + column + (match == MediaStore.MATCH_ONLY ? "=1" : "=0");
    }
    private static void add(StringBuilder s, String word, String sql, String[] columns, String end) {
        if (TextUtils.isEmpty(sql) && columns != null && columns.length > 0) sql = TextUtils.join(end + ", ", columns) + end;
        if (!TextUtils.isEmpty(sql)) s.append(word).append(sql);
    }

    /** The file an app means with a name and a folder, always inside of its storage. */
    private static File file(ContentValues v, String folder, String name) {
        String dir = v.getAsString("relative_path"), data = v.getAsString("_data");
        File f = data != null ? new File(data.replaceFirst("^/(sdcard|storage/emulated/0|storage/self/primary)/", ROOT + "/"))
                : new File(new File(ROOT, dir == null ? folder : dir), FileUtils.buildValidExtFilename(name));
        try {
            File real = f.getCanonicalFile();
            if (!FileUtils.contains(ROOT.getCanonicalFile(), real)) throw new IllegalArgumentException("This is outside of the storage.");
            return new File(ROOT, real.getPath().substring(ROOT.getCanonicalPath().length() + 1));
        } catch (IOException e) {
            throw new IllegalArgumentException(e);
        }
    }
    @Override public synchronized Uri insert(Uri u, ContentValues given) {
        Place p = new Place(u);
        if (p.nothing || !p.files()) return null;
        ContentValues v = given == null ? new ContentValues() : new ContentValues(given);
        String mime = v.getAsString("mime_type"), name = v.getAsString("_display_name");
        if (TextUtils.isEmpty(name)) name = v.getAsString("title");
        if (TextUtils.isEmpty(name)) name = String.valueOf(System.currentTimeMillis());
        if (mime == null) mime = p.where.equals("media_type=1") ? "image/jpeg" : p.where.equals("media_type=2") ? "audio/mpeg"
                : p.where.equals("media_type=3") ? "video/mp4" : MimeType.of(name);
        File f = file(v, p.folder, name);
        f.getParentFile().mkdirs();
        long id;
        try {
            if (v.getAsString("_data") == null) f = FileUtils.buildUniqueFile(f.getParentFile(), mime, f.getName());
            f.createNewFile();
            try (Cursor c = table().rawQuery("SELECT _id FROM files WHERE _data=?", new String[] {f.getPath()})) { id = c.moveToFirst() ? c.getLong(0) : 0; }
            id = scan(f, hidden(f), id);
        } catch (IOException e) {
            Log.w("AXE", "AXE_MEDIA " + e);
            return null;
        }
        set(id, v);
        Uri made = ContentUris.withAppendedId(plain(u), id);
        changed(made);
        return made;
    }
    /** What the app says about a file, except what follows from the file itself. */
    private void set(long id, ContentValues v) {
        ContentValues own = new ContentValues();
        for (String key : v.keySet())
            if (COLUMNS.contains(key) && !key.startsWith("_") && !key.equals("relative_path") && !key.startsWith("bucket_") && !key.equals("media_type")
                    && !key.equals("mime_type")) own.put(key, v.getAsString(key));
        if (own.size() > 0) table().update("files", own, "_id=" + id, null);
    }
    private static Uri plain(Uri u) { return u.buildUpon().clearQuery().fragment(null).build(); }
    private void changed(Uri u) {
        walked = 0;
        getContext().getContentResolver().notifyChange(u, null);
    }

    @Override public synchronized int update(Uri u, ContentValues v, String selection, String[] args) {
        Place p = new Place(u);
        if (p.nothing || !p.files() || v == null) return 0;
        walk();
        Map<Long, File> found = found(p, selection, args);
        for (Map.Entry<Long, File> e : found.entrySet()) {
            File f = e.getValue();
            if (v.containsKey("_display_name") || v.containsKey("relative_path") || v.containsKey("_data")) {
                String name = v.getAsString("_display_name");
                File to = file(v, f.getParent().equals(ROOT.getPath()) ? "" : f.getParent().substring(ROOT.getPath().length() + 1), name == null ? f.getName() : name);
                if (!to.equals(f)) {
                    to.getParentFile().mkdirs();
                    if (to.exists() || !f.renameTo(to)) throw new IllegalStateException("The file could not be moved.");
                    f = to;
                }
            }
            scan(f, hidden(f), e.getKey());
            set(e.getKey(), v);
        }
        if (!found.isEmpty()) changed(u);
        return found.size();
    }
    @Override public synchronized int delete(Uri u, String selection, String[] args) {
        Place p = new Place(u);
        if (p.nothing || !p.files()) return 0;
        walk();
        Map<Long, File> found = found(p, selection, args);
        boolean files = !"false".equals(u.getQueryParameter(MediaStore.PARAM_DELETE_DATA));
        for (Map.Entry<Long, File> e : found.entrySet()) {
            if (files) e.getValue().delete();
            table().delete("files", "_id=" + e.getKey(), null);
        }
        if (!found.isEmpty()) changed(u);
        return found.size();
    }
    private Map<Long, File> found(Place p, String selection, String[] args) {
        Map<Long, File> found = new LinkedHashMap<>();
        // Files of the user are not for changing.
        try (Cursor c = rows(p, "_id, _data", and("_data NOT LIKE '" + USER + "%'", selection), args)) { while (c.moveToNext()) found.put(c.getLong(0), new File(c.getString(1))); }
        return found;
    }

    /** Path of a file of the user, null for all others. */
    private String user(Uri u) {
        Place p = new Place(u);
        if (p.nothing || p.id < 0 || !p.files()) return null;
        synchronized (this) {
            try (Cursor c = rows(p, "_data", null, null)) {
                return c.moveToFirst() && c.getString(0).startsWith(USER) ? c.getString(0).substring(USER.length()) : null;
            }
        }
    }
    private File file(Uri u) throws FileNotFoundException {
        Place p = new Place(u);
        if (!p.nothing && p.id >= 0 && p.files()) {
            for (File f : found(p, null, null).values()) return f;
            synchronized (this) { walk(); }
            for (File f : found(p, null, null).values()) return f;
        }
        throw new FileNotFoundException("There is no such file: " + u);
    }
    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        List<String> path = u.getPathSegments();
        if (path.contains("albumart")) return cover(u, path.indexOf("albumart") == 2);
        int m = ParcelFileDescriptor.parseMode(mode);
        String user = user(u);
        if (user != null) {
            if (m != ParcelFileDescriptor.MODE_READ_ONLY) throw new FileNotFoundException("This file of the user cannot be changed.");
            return read(user);
        }
        File f = file(u);
        if (m == ParcelFileDescriptor.MODE_READ_ONLY) return ParcelFileDescriptor.open(f, m);
        try {
            return ParcelFileDescriptor.open(f, m, new Handler(Looper.getMainLooper()), e -> changed(plain(u)));
        } catch (FileNotFoundException e) {
            throw e;
        } catch (IOException e) {
            throw new FileNotFoundException(e.toString());
        }
    }
    @Override public AssetFileDescriptor openTypedAssetFile(Uri u, String type, Bundle o, CancellationSignal signal) throws FileNotFoundException {
        android.graphics.Point size = o == null ? null : o.getParcelable(ContentResolver.EXTRA_SIZE, android.graphics.Point.class);
        if (size != null && type != null && type.startsWith("image/") && !u.getPathSegments().contains("albumart")) {
            String mime = getType(u);
            if (mime != null && !mime.startsWith("image/")) return new AssetFileDescriptor(small(openFile(u, "r"), mime.startsWith("audio/"), size.x, size.y), 0, AssetFileDescriptor.UNKNOWN_LENGTH);
        }
        return new AssetFileDescriptor(openFile(u, "r"), 0, AssetFileDescriptor.UNKNOWN_LENGTH);
    }
    /** Picture of an album: that of its first song which has one. */
    private ParcelFileDescriptor cover(Uri u, boolean album) throws FileNotFoundException {
        List<String> path = u.getPathSegments();
        long id = -1;
        try { id = Long.parseLong(path.get(3)); } catch (RuntimeException e) { /* no number */ }
        List<String> songs = new ArrayList<>();
        synchronized (this) {
            walk();
            try (Cursor c = table().rawQuery("SELECT _data FROM files WHERE media_type=2 AND " + (album ? "album_id=" : "_id=") + id + " LIMIT 20", null)) {
                while (c.moveToNext()) songs.add(c.getString(0));
            }
        }
        for (String s : songs) try {
            return small(s.startsWith(USER) ? read(s.substring(USER.length())) : ParcelFileDescriptor.open(new File(s), ParcelFileDescriptor.MODE_READ_ONLY), true, 512, 512);
        } catch (FileNotFoundException e) { /* the next one */ }
        throw new FileNotFoundException("There is no picture.");
    }
    /** The picture inside of a song or one out of a film. */
    private static ParcelFileDescriptor small(ParcelFileDescriptor from, boolean sound, int w, int h) throws FileNotFoundException {
        MediaMetadataRetriever r = new MediaMetadataRetriever();
        File t = null;
        try (ParcelFileDescriptor fd = from) {
            r.setDataSource(fd.getFileDescriptor());
            byte[] data = null;
            if (sound) data = r.getEmbeddedPicture();
            else {
                Bitmap b = r.getScaledFrameAtTime(-1, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, Math.max(w, 1), Math.max(h, 1));
                if (b != null) {
                    ByteArrayOutputStream out = new ByteArrayOutputStream();
                    b.compress(Bitmap.CompressFormat.JPEG, 90, out);
                    data = out.toByteArray();
                }
            }
            if (data != null) {
                t = File.createTempFile("small", null, TABLE.getParentFile());
                try (OutputStream out = new FileOutputStream(t)) { out.write(data); }
                return ParcelFileDescriptor.open(t, ParcelFileDescriptor.MODE_READ_ONLY);
            }
        } catch (IOException | RuntimeException e) {
            Log.i("AXE", "AXE_MEDIA " + e);
        } finally {
            try { r.release(); } catch (IOException e) { /* gone anyway */ }
            if (t != null) t.delete();
        }
        throw new FileNotFoundException("There is no picture.");
    }

    @Override public Bundle call(String method, String arg, Bundle extras) {
        Bundle out = new Bundle();
        switch (method) {
            case MediaStore.SCAN_FILE_CALL: {
                Uri from = extras == null ? null : extras.getParcelable(Intent.EXTRA_STREAM, Uri.class);
                String path = from != null ? from.getPath() : arg;
                Uri made = path == null ? null : scan(path);
                out.putParcelable(Intent.EXTRA_STREAM, made);
                return out;
            }
            case MediaStore.SCAN_VOLUME_CALL:
            case MediaStore.WAIT_FOR_IDLE_CALL:
                synchronized (this) { walked = 0; walk(); }
                return out;
            case MediaStore.GET_VERSION_CALL: out.putString(Intent.EXTRA_TEXT, "1"); return out;
            case MediaStore.GET_GENERATION_CALL: out.putLong(Intent.EXTRA_INDEX, System.currentTimeMillis() / 1000); return out;
            case "get_original_media_format_file_descriptor":
                out.putParcelable(MediaStore.EXTRA_FILE_DESCRIPTOR, extras.getParcelable(MediaStore.EXTRA_FILE_DESCRIPTOR, ParcelFileDescriptor.class));
                return out;
            case MediaStore.GET_DOCUMENT_URI_CALL:
            case MediaStore.GET_MEDIA_URI_CALL: {
                Uri from = extras.getParcelable(MediaStore.EXTRA_URI, Uri.class);
                try {
                    out.putParcelable(MediaStore.EXTRA_URI, method.equals(MediaStore.GET_DOCUMENT_URI_CALL) ? Shared.of(file(from)) : scan(Shared.path(from)));
                } catch (FileNotFoundException | IllegalArgumentException e) {
                    Log.i("AXE", "AXE_MEDIA " + e);
                }
                return out;
            }
            default:
                Log.i("AXE", "AXE_UNIMPLEMENTED media " + method);
                return out;
        }
    }
    private synchronized Uri scan(String path) {
        File f;
        ContentValues v = new ContentValues();
        v.put("_data", path);
        try { f = file(v, null, null); } catch (IllegalArgumentException e) { return null; }
        if (!f.isFile()) { walked = 0; walk(); return null; }
        long id;
        try (Cursor c = table().rawQuery("SELECT _id FROM files WHERE _data=?", new String[] {f.getPath()})) { id = c.moveToFirst() ? c.getLong(0) : 0; }
        id = scan(f, hidden(f), id);
        String mime = MimeType.of(f.getName()), kind = mime.split("/")[0];
        String base = "content://media/external_primary/" + (kind.equals("image") ? "images/media" : kind.equals("audio") || kind.equals("video") ? kind + "/media" : "file");
        Uri made = ContentUris.withAppendedId(Uri.parse(base), id);
        changed(made);
        return made;
    }
}
