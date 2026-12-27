package org.anyos.axe;

import android.app.ContentProviderHolder;
import android.app.DownloadManager;
import android.app.Notification;
import android.app.PendingIntent;
import android.content.*;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteQueryBuilder;
import android.net.Uri;
import android.os.*;
import android.util.Log;
import java.io.*;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The service behind `DownloadManager`. It works inside the app and has no
 * more rights than the app: files go where the app itself can write, and what
 * the end of the app interrupts goes on when the app needs downloads again.
 */
final class Downloads extends ContentProvider {
    static final String AUTHORITY = "downloads";
    private static final Uri ALL = Uri.parse("content://downloads/my_downloads");
    private static final File TABLE = new File("/data/media/downloads.db"), OWN = new File("/data/media/downloads");
    /** States of a row, as `DownloadManager` knows them. Errors of the server keep their number. */
    private static final int PENDING = 190, RUNNING = 192, WAITING = 194, DONE = 200, FILE_ERROR = 492, UNHANDLED = 494,
            DATA_ERROR = 495, REDIRECTS = 497, NO_SPACE = 498;
    /** The app said where the file goes, or it brought a file that is complete. */
    private static final int TO_FILE = 4, COMPLETE = 6;
    private static final int ATTEMPTS = 5, HOPS = 8;
    private static final String[] NUMBERS = {"is_public_api", "scanned", "visibility", "destination", "allowed_network_types",
            "allow_roaming", "allow_metered", "flags", "is_visible_in_downloads_ui", "status", "total_bytes", "current_bytes",
            "lastmod", "allow_write", "deleted", "numfailed", "bypass_recommended_size_limit", "_size"};
    private static final String[] TEXTS = {"uri", "notificationpackage", "title", "description", "mimetype", "hint", "_data",
            "mediaprovider_uri", "etag", "errorMsg", "headers", "_display_name"};
    private static final Set<String> COLUMNS = new HashSet<>();
    /** Columns with the names that `DownloadManager` has for them. It fills in the last two itself. */
    private static final Map<String, String> NAMES = new HashMap<>();
    static {
        COLUMNS.addAll(Arrays.asList(NUMBERS));
        COLUMNS.addAll(Arrays.asList(TEXTS));
        NAMES.put("_id", "_id");
        for (String c : COLUMNS) NAMES.put(c, c);
        for (String[] pair : new String[][] {{"_data", "local_filename"}, {"mimetype", "media_type"}, {"total_bytes", "total_size"},
                {"lastmod", "last_modified_timestamp"}, {"current_bytes", "bytes_so_far"}, {"''", "local_uri"}, {"''", "reason"}})
            NAMES.put(pair[1], pair[0] + " AS " + pair[1]);
    }
    private static Downloads instance;
    private final ExecutorService workers = Executors.newFixedThreadPool(3, r -> new Thread(r, "axe-download"));
    /** Rows that a worker has or will have. */
    private final Set<Long> busy = new HashSet<>();
    private SQLiteDatabase table;

    static ProviderInfo info() {
        ProviderInfo info = Folders.info();
        info.authority = AUTHORITY;
        info.name = "org.anyos.axe.Downloads";
        info.readPermission = info.writePermission = null;
        return info;
    }
    static synchronized ContentProviderHolder holder() {
        ProviderInfo info = info();
        if (instance == null) {
            instance = new Downloads();
            instance.attachInfo(android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
        }
        ContentProviderHolder h = new ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }
    @Override public boolean onCreate() {
        StringBuilder s = new StringBuilder("CREATE TABLE IF NOT EXISTS downloads (_id INTEGER PRIMARY KEY AUTOINCREMENT");
        for (String c : NUMBERS) s.append(", ").append(c).append(" INTEGER");
        for (String c : TEXTS) s.append(", ").append(c).append(" TEXT");
        try {
            table = SQLiteDatabase.openOrCreateDatabase(TABLE, null);
            table.execSQL(s + ")");
        } catch (android.database.sqlite.SQLiteException e) {
            Log.w("AXE", "AXE_DOWNLOADS " + e);
            if (table != null) table.close();
            SQLiteDatabase.deleteDatabase(TABLE);
            table = SQLiteDatabase.openOrCreateDatabase(TABLE, null);
            table.execSQL(s + ")");
        }
        try (Cursor c = table.rawQuery("SELECT _id FROM downloads WHERE status<" + DONE, null)) {
            while (c.moveToNext()) begin(c.getLong(0));
        }
        return true;
    }

    // --- What DownloadManager asks for ----------------------------------------
    /** The number at the end of an address, or -1 for all rows. */
    private static long id(Uri u) {
        try { return Long.parseLong(u.getLastPathSegment()); } catch (NumberFormatException e) { return -1; }
    }
    private static String where(Uri u, String selection) {
        long id = id(u);
        String own = id < 0 ? "1" : "_id=" + id;
        return selection == null || selection.isEmpty() ? own : own + " AND (" + selection + ")";
    }
    @Override public Uri insert(Uri u, ContentValues given) {
        ContentValues v = new ContentValues();
        StringBuilder headers = new StringBuilder();
        for (String key : given.keySet()) {
            if (COLUMNS.contains(key)) v.put(key, given.getAsString(key));
            else if (key.startsWith("http_header_")) headers.append(given.getAsString(key)).append('\n');
        }
        // "true" is no number.
        for (String key : NUMBERS) if (given.get(key) instanceof Boolean) v.put(key, given.getAsBoolean(key) ? 1 : 0);
        v.put("headers", headers.toString());
        v.put("lastmod", System.currentTimeMillis());
        v.put("deleted", 0);  // The questions of `DownloadManager` compare it.
        boolean complete = Integer.valueOf(COMPLETE).equals(given.getAsInteger("destination"));
        if (complete) {
            String file = given.getAsString("_data");
            if (file == null) throw new IllegalArgumentException("no file");
            v.put("_display_name", new File(file).getName());
            v.put("_size", given.getAsString("total_bytes"));
            v.put("current_bytes", given.getAsString("total_bytes"));
        } else {
            v.put("status", PENDING);
            v.put("total_bytes", -1);
            v.put("current_bytes", 0);
            v.remove("_data");
        }
        long id = table.insertOrThrow("downloads", null, v);
        if (!complete) begin(id);
        changed(id);
        return ContentUris.withAppendedId(ALL, id);
    }
    @Override public Cursor query(Uri u, String[] projection, String selection, String[] args, String order) {
        SQLiteQueryBuilder q = new SQLiteQueryBuilder();
        q.setTables("downloads");
        q.setProjectionMap(NAMES);
        Cursor c = q.query(table, projection, where(u, selection), args, null, null, order);
        c.setNotificationUri(getContext().getContentResolver(), ALL);
        return c;
    }
    @Override public int update(Uri u, ContentValues given, String selection, String[] args) {
        ContentValues v = new ContentValues();
        for (String key : given.keySet()) if (COLUMNS.contains(key) && !key.equals("headers")) v.put(key, given.getAsString(key));
        for (String key : NUMBERS) if (given.get(key) instanceof Boolean) v.put(key, given.getAsBoolean(key) ? 1 : 0);
        List<Long> rows = rows(u, selection, args);
        for (long id : rows) {
            if (v.size() > 0) table.update("downloads", v, "_id=" + id, null);
            if (Integer.valueOf(PENDING).equals(given.getAsInteger("status"))) begin(id);
            changed(id);
        }
        return rows.size();
    }
    @Override public int delete(Uri u, String selection, String[] args) {
        List<Long> rows = rows(u, selection, args);
        for (long id : rows) {
            String file = text(id, "_data");
            // A worker notices that its row is gone.
            table.delete("downloads", "_id=" + id, null);
            if (file != null) new File(file).delete();
            changed(id);
        }
        return rows.size();
    }
    private List<Long> rows(Uri u, String selection, String[] args) {
        List<Long> rows = new ArrayList<>();
        try (Cursor c = table.query("downloads", new String[] {"_id"}, where(u, selection), args, null, null, null)) {
            while (c.moveToNext()) rows.add(c.getLong(0));
        }
        return rows;
    }
    private String text(long id, String column) {
        try (Cursor c = table.query("downloads", new String[] {column}, "_id=" + id, null, null, null, null)) {
            return c.moveToFirst() ? c.getString(0) : null;
        }
    }
    @Override public String getType(Uri u) { return text(id(u), "mimetype"); }
    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        String file = text(id(u), "_data");
        if (file == null) throw new FileNotFoundException("No file for " + u);
        return ParcelFileDescriptor.open(new File(file), ParcelFileDescriptor.parseMode(mode));
    }
    @Override public Bundle call(String method, String arg, Bundle extras) {
        if ("create_external_public_dir".equals(method)) {
            File dir = Environment.getExternalStoragePublicDirectory(extras.getString("dir_type"));
            if (!dir.isDirectory() && !dir.mkdirs()) throw new IllegalStateException("Unable to create directory: " + dir);
        }
        return new Bundle();
    }
    private void changed(long id) {
        getContext().getContentResolver().notifyChange(ContentUris.withAppendedId(ALL, id), null);
    }

    // --- Loading --------------------------------------------------------------
    private static final class Stop extends IOException {
        final int status;
        Stop(int status, String why) { super(why); this.status = status; }
    }
    /** The app has removed the row. */
    private static final class Gone extends IOException {}

    private void begin(long id) {
        synchronized (busy) { if (!busy.add(id)) return; }
        workers.execute(() -> {
            try {
                load(id);
            } finally {
                synchronized (busy) { busy.remove(id); }
            }
        });
    }
    private void set(long id, ContentValues v) throws Gone {
        v.put("lastmod", System.currentTimeMillis());
        if (table.update("downloads", v, "_id=" + id, null) == 0) throw new Gone();
        changed(id);
    }
    private void status(long id, int status, String why) throws Gone {
        ContentValues v = new ContentValues();
        v.put("status", status);
        v.put("errorMsg", why);
        set(id, v);
    }
    private void load(long id) {
        File file = null;
        int status;
        try {
            for (int attempt = 1; ; attempt++) {
                status(id, RUNNING, null);
                try {
                    if (file == null) file = file(id);
                    fetch(id, file);
                    status = DONE;
                    break;
                } catch (Stop e) {
                    Log.i("AXE", "AXE_DOWNLOAD " + e.status + " " + e.getMessage());
                    status = e.status;
                    status(id, status, e.getMessage());
                    break;
                } catch (Gone e) {
                    throw e;
                } catch (IOException | RuntimeException e) {
                    Log.i("AXE", "AXE_DOWNLOAD " + e);
                    boolean full = e.getCause() instanceof android.system.ErrnoException
                            && ((android.system.ErrnoException) e.getCause()).errno == android.system.OsConstants.ENOSPC;
                    if (full || attempt == ATTEMPTS) {
                        status = full ? NO_SPACE : DATA_ERROR;
                        status(id, status, e.toString());
                        break;
                    }
                    status(id, WAITING, e.toString());
                    SystemClock.sleep(2000L << attempt);
                }
            }
            if (status != DONE && file != null) file.delete();
        } catch (Gone e) {
            if (file != null) file.delete();
            return;
        }
        Log.i("AXE", "AXE_DOWNLOAD ended " + status);
        if (status == DONE) tell(id);
        Components.broadcast(new Intent(DownloadManager.ACTION_DOWNLOAD_COMPLETE).setPackage(Packages.app.packageName)
                .putExtra(DownloadManager.EXTRA_DOWNLOAD_ID, id), null, 0, null, null, false);
    }

    /** The file of a row, which is created with its first attempt. */
    private File file(long id) throws IOException {
        String known = text(id, "_data"), hint = text(id, "hint");
        if (known != null) return new File(known);
        File f;
        if (hint != null && String.valueOf(TO_FILE).equals(text(id, "destination"))) {
            Uri to = Uri.parse(hint);
            if (!"file".equals(to.getScheme()) || to.getPath() == null) throw new Stop(FILE_ERROR, "not a file: " + hint);
            f = new File(to.getPath());
        } else {
            f = new File(OWN, id + "-" + android.webkit.URLUtil.guessFileName(text(id, "uri"), null, text(id, "mimetype")));
        }
        File dir = f.getParentFile();
        if (!dir.isDirectory() && !dir.mkdirs()) throw new Stop(FILE_ERROR, "no folder " + dir);
        String name = f.getName();
        int dot = name.lastIndexOf('.');
        String stem = dot > 0 ? name.substring(0, dot) : name, end = dot > 0 ? name.substring(dot) : "";
        try {
            for (int n = 1; !f.createNewFile(); n++) f = new File(dir, stem + "-" + n + end);
        } catch (IOException e) {
            throw new Stop(FILE_ERROR, e.toString());
        }
        ContentValues v = new ContentValues();
        v.put("_data", f.getPath());
        v.put("_display_name", f.getName());
        try {
            set(id, v);
        } catch (Gone e) {
            f.delete();
            throw e;
        }
        return f;
    }

    private void fetch(long id, File file) throws IOException {
        String etag = text(id, "etag"), headers = text(id, "headers");
        long have = etag == null ? 0 : file.length();
        URL url = new URL(text(id, "uri"));
        HttpURLConnection c = null;
        try {
            for (int hop = 0; ; hop++) {
                if (hop == HOPS) throw new Stop(REDIRECTS, "too many redirections");
                c = (HttpURLConnection) url.openConnection();
                c.setInstanceFollowRedirects(false);
                c.setConnectTimeout(20_000);
                c.setReadTimeout(20_000);
                for (String line : headers == null ? new String[0] : headers.split("\n")) {
                    int colon = line.indexOf(':');
                    if (colon > 0) c.addRequestProperty(line.substring(0, colon).trim(), line.substring(colon + 1).trim());
                }
                // Otherwise the length says nothing about the file.
                c.setRequestProperty("Accept-Encoding", "identity");
                if (have > 0) {
                    c.setRequestProperty("Range", "bytes=" + have + "-");
                    c.setRequestProperty("If-Match", etag);
                }
                int code = c.getResponseCode();
                if (code >= 301 && code <= 303 || code == 307 || code == 308) {
                    String to = c.getHeaderField("Location");
                    if (to == null) throw new Stop(UNHANDLED, "redirection to nowhere");
                    URL next = new URL(url, to);
                    c.disconnect();
                    if (!next.getProtocol().equals("http") && !next.getProtocol().equals("https"))
                        throw new Stop(UNHANDLED, "redirection to " + next.getProtocol());
                    // Passwords in headers are for the first server only.
                    if (!next.getHost().equalsIgnoreCase(url.getHost()) || url.getProtocol().equals("https") && !next.getProtocol().equals("https"))
                        headers = null;
                    url = next;
                    continue;
                }
                if (code == 206 && have > 0) break;
                if (code == 200) { have = 0; break; }
                if ((code == 412 || code == 416) && have > 0) {
                    // The server has another file by now.
                    c.disconnect();
                    have = 0;
                    continue;
                }
                if (code == 503) throw new IOException("the server is busy");
                throw new Stop(code >= 400 && code < 600 ? code : UNHANDLED, "the server answered " + code);
            }
            copy(id, file, c, have);
        } finally {
            if (c != null) c.disconnect();
        }
    }
    private void copy(long id, File file, HttpURLConnection c, long have) throws IOException {
        long length = c.getContentLengthLong(), total = length < 0 ? -1 : have + length, shown = 0;
        ContentValues v = new ContentValues();
        v.put("total_bytes", total);
        v.put("current_bytes", have);
        v.put("etag", c.getHeaderField("ETag"));
        String type = c.getContentType();
        if (text(id, "mimetype") == null && type != null) v.put("mimetype", type.split(";")[0].trim().toLowerCase(Locale.ROOT));
        set(id, v);
        try (InputStream in = c.getInputStream(); FileOutputStream out = new FileOutputStream(file, have > 0)) {
            byte[] data = new byte[1 << 16];
            for (int n; (n = in.read(data)) >= 0; ) {
                out.write(data, 0, n);
                have += n;
                if (SystemClock.uptimeMillis() - shown < 300) continue;
                shown = SystemClock.uptimeMillis();
                v = new ContentValues();
                v.put("current_bytes", have);
                set(id, v);
            }
            out.getFD().sync();
        }
        if (total >= 0 && have != total) throw new IOException("the connection ended after " + have + " of " + total);
        v = new ContentValues();
        v.put("current_bytes", have);
        v.put("total_bytes", have);
        v.put("_size", have);
        v.put("status", DONE);
        v.putNull("errorMsg");
        set(id, v);
    }

    /**
     * Android shows a finished download if the app wants that, and a click opens
     * it. Here the file is in the storage of the app, so a click saves a copy.
     */
    private void tell(long id) {
        String visibility = text(id, "visibility"), name = text(id, "title");
        if (!"1".equals(visibility) && !"3".equals(visibility)) return;
        if (name == null || name.isEmpty()) name = text(id, "_display_name");
        Intent save = new Intent(Intent.ACTION_SEND).setType(text(id, "mimetype"))
                .putExtra(Intent.EXTRA_STREAM, ContentUris.withAppendedId(ALL, id));
        Context context = android.app.ActivityThread.currentApplication();
        Notification n = new Notification.Builder(context, "downloads").setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle(name).setContentText("Downloaded. Click to save a copy.").setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(context, (int) id, Intent.createChooser(save, null), PendingIntent.FLAG_IMMUTABLE))
                .build();
        Notices.post("axe-download", (int) id, n, false);
    }
}
