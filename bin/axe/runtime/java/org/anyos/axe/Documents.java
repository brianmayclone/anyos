package org.anyos.axe;

import android.app.Activity;
import android.content.ClipData;
import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract.Document;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.webkit.MimeTypeMap;
import java.io.FileDescriptor;
import java.io.FileNotFoundException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;

/**
 * Files the user has picked in the dialog of anyOS. The app gets the open
 * file, never its place. A file stays available until the app ends, or longer
 * if the app keeps it.
 */
final class Documents extends ContentProvider {
    static final String AUTHORITY = "org.anyos.files";
    private static final int SAVE = 1, MANY = 2, FOLDER = 4, CHANGE = 8;

    static final class Entry {
        final ParcelFileDescriptor file;
        final String name;
        final boolean write;
        Entry(ParcelFileDescriptor f, String n, boolean w) { file = f; name = n; write = w; }
    }
    private static final class Wish {
        /** One of the chosen files cannot be changed. Editors look for this. */
        boolean readOnly;
        final Activities.Record source;
        final String who;
        final int request;
        final boolean save;
        boolean folder;
        /** Set if AXE itself saves the file, not the app. */
        java.util.function.Consumer<Entry> own;
        final ArrayList<Uri> chosen = new ArrayList<>();
        Wish(Activities.Record s, String w, int r, boolean save) { source = s; who = w; request = r; this.save = save; }
    }
    private static final Map<String, Entry> files = new HashMap<>();
    private static final Map<Integer, Wish> wishes = new HashMap<>();
    private static int next;
    private static Documents instance;

    /** Show the dialog for this request. False if it does not ask for files. */
    static boolean ask(Activities.Record source, String who, int request, Intent i, String type) {
        String action = String.valueOf(i.getAction());
        boolean save = action.equals(Intent.ACTION_CREATE_DOCUMENT);
        boolean folder = action.equals(Intent.ACTION_OPEN_DOCUMENT_TREE);
        boolean images = action.equals("android.provider.action.PICK_IMAGES");
        String[] types = i.getStringArrayExtra(Intent.EXTRA_MIME_TYPES);
        if (types == null || types.length == 0) types = new String[] {type != null ? type : images ? "image/*" : "*/*"};
        if (action.equals(Intent.ACTION_PICK)) {
            // Also used for contacts and the like.
            if (type == null && i.getData() != null && "media".equals(i.getData().getAuthority()))
                types = new String[] {i.getData().getPath().contains("/video") ? "video/*"
                        : i.getData().getPath().contains("/audio") ? "audio/*" : "image/*"};
            for (String t : types) if (!t.matches("(image|video|audio)/.*")) return false;
        } else if (!save && !images && !folder && !action.equals(Intent.ACTION_OPEN_DOCUMENT) && !action.equals(Intent.ACTION_GET_CONTENT)) return false;
        if (source == null || request < 0) return false;
        boolean many = !save && (i.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, false)
                || i.getIntExtra("android.provider.extra.PICK_IMAGES_MAX", 1) > 1);
        String name = save ? i.getStringExtra(Intent.EXTRA_TITLE) : null;
        Uri known = folder ? Shared.wanted(i) : null;
        if (known != null) {
            Activities.deliver(source, who, request, Activity.RESULT_OK, new Intent().setData(known)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                            | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION));
            return true;
        }
        int id;
        synchronized (wishes) {
            id = ++next;
            Wish w = new Wish(source, who, request, save);
            w.folder = folder;
            wishes.put(id, w);
        }
        byte[] text = (extensions(types, save) + "\u001f" + (name == null ? "" : name)).getBytes(StandardCharsets.UTF_8);
        Host.send(Host.PICK, java.nio.ByteBuffer.allocate(8 + text.length).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                .putInt(id).putInt((save ? SAVE : 0) | (folder ? FOLDER : many ? MANY : 0) | (action.equals(Intent.ACTION_OPEN_DOCUMENT) ? CHANGE : 0)).put(text).array());
        return true;
    }

    /** Let the user choose where to save a file. The answer is null without a choice. */
    static void save(String name, java.util.function.Consumer<Entry> done) {
        int id;
        synchronized (wishes) {
            id = ++next;
            Wish w = new Wish(null, null, -1, true);
            w.own = done;
            wishes.put(id, w);
        }
        byte[] text = ("\u001f" + name).getBytes(StandardCharsets.UTF_8);
        Host.send(Host.PICK, java.nio.ByteBuffer.allocate(8 + text.length).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                .putInt(id).putInt(SAVE).put(text).array());
    }

    /** The file name extensions of these types. Empty for any file. */
    private static String extensions(String[] types, boolean save) {
        TreeSet<String> found = new TreeSet<>();
        if (save) return "";
        libcore.content.type.MimeMap map = libcore.content.type.MimeMap.getDefault();
        for (String t : types) {
            t = Intent.normalizeMimeType(t);
            if (t == null || t.startsWith("*") || t.equals("application/octet-stream")) return "";
            int before = found.size();
            for (String e : map.extensions()) {
                String m = map.guessMimeTypeFromExtension(e);
                if (t.equals(m) || t.endsWith("/*") && m != null && m.startsWith(t.substring(0, t.length() - 1))) found.add(e);
            }
            // A type nobody knows must not hide the file from the user.
            if (found.size() == before) return "";
        }
        return String.join(",", found);
    }

    private static volatile boolean shared;

    /** The next files come from the desktop, to be opened or shared with the app. */
    static void expect(boolean share) {
        shared = share;
        synchronized (wishes) { wishes.put(0, new Wish(null, null, -1, false)); }
    }

    /** The intent that shows a document in this app. Null if it cannot. */
    static Intent view(Uri uri) {
        String type = instance().getType(uri);
        Intent i = new Intent(Intent.ACTION_VIEW).addCategory(Intent.CATEGORY_DEFAULT).setDataAndType(uri, type)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        if (!Packages.activities(i, type).isEmpty()) return i;
        // Some apps only take a file that is shared with them.
        return share(java.util.Collections.singletonList(uri));
    }

    /** The intent that shares documents with this app. Null if it does not take them. */
    static Intent share(List<Uri> documents) {
        String type = null;
        ClipData clip = null;
        ArrayList<Uri> uris = new ArrayList<>();
        for (Uri document : documents) {
            // Apps look for the path of a document with a provider they know, and read others.
            Uri uri = new Uri.Builder().scheme("content").authority(AUTHORITY).appendPath("shared").appendPath(document.getPathSegments().get(1)).build();
            uris.add(uri);
            String one = instance().getType(uri);
            type = type == null || type.equals(one) ? one
                    : type.substring(0, type.indexOf('/')).equals(one.substring(0, one.indexOf('/'))) ? type.substring(0, type.indexOf('/')) + "/*" : "*/*";
            if (clip == null) clip = new ClipData("", new String[] {one}, new ClipData.Item(uri));
            else clip.addItem(new ClipData.Item(uri));
        }
        Intent i = new Intent(uris.size() == 1 ? Intent.ACTION_SEND : Intent.ACTION_SEND_MULTIPLE)
                .addCategory(Intent.CATEGORY_DEFAULT).setType(type)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_GRANT_READ_URI_PERMISSION);
        if (uris.size() == 1) i.putExtra(Intent.EXTRA_STREAM, uris.get(0));
        else i.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris);
        i.setClipData(clip);
        return Packages.activities(i, type).isEmpty() ? null : i;
    }

    /** Extensions of the files that this app can show, "*" for any. */
    static String viewable() { return takes(Intent.ACTION_VIEW); }

    /** Extensions of the files that this app takes with an action, "*" for any. */
    static String takes(String action) {
        java.util.TreeMap<String, String> types = types(action);
        return types == null ? "*" : String.join(",", types.keySet());
    }

    /** The same with the kind of each file: ".pdf=application/pdf .txt=text/plain". */
    static String viewableTypes() {
        java.util.TreeMap<String, String> types = types(Intent.ACTION_VIEW);
        if (types == null) return "*";
        StringBuilder all = new StringBuilder();
        for (Map.Entry<String, String> e : types.entrySet()) all.append(all.length() == 0 ? "." : " .").append(e.getKey()).append('=').append(e.getValue());
        return all.toString();
    }

    /** Every known extension with its type that this app takes. Null for any file. */
    private static java.util.TreeMap<String, String> types(String action) {
        libcore.content.type.MimeMap map = libcore.content.type.MimeMap.getDefault();
        Map<String, Boolean> known = new HashMap<>();
        if (takes(action, "bin", "application/octet-stream")) return null;
        java.util.TreeMap<String, String> found = new java.util.TreeMap<>();
        for (String e : map.extensions()) {
            String type = map.guessMimeTypeFromExtension(e);
            // Filters can also look at the end of the name.
            if (type != null && (Boolean.TRUE.equals(known.get(type)) || takes(action, e, type))) {
                known.put(type, true);
                found.put(e, type);
            }
        }
        return found;
    }
    private static boolean takes(String action, String extension, String type) {
        Uri uri = new Uri.Builder().scheme("content").authority(AUTHORITY).appendPath("document").appendPath("1:file." + extension).build();
        return !Packages.activities(new Intent(action).addCategory(Intent.CATEGORY_DEFAULT)
                .setDataAndType(Intent.ACTION_VIEW.equals(action) ? uri : null, type), type).isEmpty();
    }

    /** A chosen file, or the end of the choice without a name. */
    static void chosen(int id, int fd, String name, boolean writable) {
        Wish w;
        synchronized (wishes) { w = name.isEmpty() ? wishes.remove(id) : wishes.get(id); }
        ParcelFileDescriptor file = fd < 0 ? null : ParcelFileDescriptor.adoptFd(fd);
        if (w == null) {
            android.os.FileUtils.closeQuietly(file);
            return;
        }
        if (!name.isEmpty()) {
            if (w.folder) {
                android.os.FileUtils.closeQuietly(file);
                String[] parts = name.split("\u001f", 2);
                w.chosen.add(android.provider.DocumentsContract.buildTreeDocumentUri(Folders.AUTHORITY, parts[0] + ":" + (parts.length > 1 ? parts[1] : "")));
                return;
            }
            String[] parts = name.split("\u001f", 2);
            if (file == null || parts.length < 2) {
                android.os.FileUtils.closeQuietly(file);
                return;
            }
            // The path has one part only, with the name for apps that look for an extension.
            String key;
            synchronized (files) {
                key = parts[0] + ":" + parts[1];
                files.put(key, new Entry(file, parts[1], w.save || writable));
            }
            w.readOnly |= !w.save && !writable;
            w.chosen.add(new Uri.Builder().scheme("content").authority(AUTHORITY).appendPath("document").appendPath(key).build());
            return;
        }
        if (w.own != null) {
            Entry e = null;
            if (!w.chosen.isEmpty()) synchronized (files) { e = files.get(w.chosen.get(0).getPathSegments().get(1)); }
            w.own.accept(e);
            return;
        }
        if (id == 0) {
            Activities.begin(w.chosen, shared);
            return;
        }
        Intent data = null;
        if (!w.chosen.isEmpty()) {
            data = new Intent();
            Uri first = w.chosen.get(0);
            if (w.chosen.size() == 1) data.setData(first);
            ClipData clip = new ClipData("", new String[] {"*/*"}, new ClipData.Item(first));
            for (Uri u : w.chosen.subList(1, w.chosen.size())) clip.addItem(new ClipData.Item(u));
            data.setClipData(clip);
            data.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | (w.readOnly ? 0 : Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                    | (w.folder ? Intent.FLAG_GRANT_PREFIX_URI_PERMISSION : 0));
        }
        android.util.Log.i("AXE", "AXE_PICKED " + w.chosen.size());
        Activities.deliver(w.source, w.who, w.request, data == null ? Activity.RESULT_CANCELED : Activity.RESULT_OK, data);
    }

    private static Documents instance() {
        holder();
        return instance;
    }

    static ProviderInfo info() {
        ProviderInfo info = new ProviderInfo();
        info.authority = AUTHORITY;
        info.name = "org.anyos.axe.Documents";
        info.packageName = "android";
        info.exported = true;
        info.grantUriPermissions = true;
        info.applicationInfo = Packages.system();
        return info;
    }
    static synchronized android.app.ContentProviderHolder holder() {
        ProviderInfo info = info();
        if (instance == null) {
            instance = new Documents();
            instance.attachInfo(android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
        }
        android.app.ContentProviderHolder h = new android.app.ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }

    private static Entry entry(Uri uri) throws FileNotFoundException {
        List<String> path = uri.getPathSegments();
        String key = path.size() == 2 ? path.get(1) : "";
        Entry e;
        synchronized (files) { e = files.get(key); }
        if (e != null) return e;
        // The app may have kept it when it ran before.
        int colon = key.indexOf(':');
        e = colon < 0 || !Processes.first() ? null : Folders.reopen(key.substring(0, colon + 1));
        if (e == null || !e.name.equals(key.substring(colon + 1))) throw new FileNotFoundException("This file is not available any more.");
        synchronized (files) { files.put(key, e); }
        return e;
    }
    static String type(String name) {
        int dot = name.lastIndexOf('.');
        String t = dot < 0 ? null : MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(dot + 1).toLowerCase(java.util.Locale.ROOT));
        return t == null ? "application/octet-stream" : t;
    }

    @Override public boolean onCreate() { return true; }
    @Override public String getType(Uri uri) {
        try {
            return type(entry(uri).name);
        } catch (FileNotFoundException e) {
            return null;
        }
    }
    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        return open(entry(uri), mode);
    }
    /** The file once more, with a position of its own. */
    static ParcelFileDescriptor open(Entry e, String mode) throws FileNotFoundException {
        int flags = ParcelFileDescriptor.parseMode(mode);
        if ((flags & ParcelFileDescriptor.MODE_WRITE_ONLY) != 0 && !e.write) throw new FileNotFoundException("This file was opened for reading.");
        FileDescriptor own = e.file.getFileDescriptor();
        try {
            // Every reader needs a position of its own.
            int access = !e.write ? OsConstants.O_RDONLY : OsConstants.O_RDWR;
            FileDescriptor again = Os.open("/proc/self/fd/" + e.file.getFd(), access | OsConstants.O_CLOEXEC, 0);
            try {
                android.system.StructStat a = Os.fstat(again), b = Os.fstat(own);
                if (a.st_ino != b.st_ino || a.st_dev != b.st_dev) throw new ErrnoException("open", OsConstants.ESTALE);
                if ((flags & ParcelFileDescriptor.MODE_TRUNCATE) != 0) Os.ftruncate(again, 0);
                if ((flags & ParcelFileDescriptor.MODE_APPEND) != 0) Os.lseek(again, 0, OsConstants.SEEK_END);
                return ParcelFileDescriptor.dup(again);
            } finally {
                Os.close(again);
            }
        } catch (ErrnoException | java.io.IOException x) {
            android.util.Log.w("AXE", "AXE_NO_REOPEN " + x);
        }
        try {
            if ((flags & ParcelFileDescriptor.MODE_TRUNCATE) != 0) Os.ftruncate(own, 0);
            Os.lseek(own, 0, (flags & ParcelFileDescriptor.MODE_APPEND) != 0 ? OsConstants.SEEK_END : OsConstants.SEEK_SET);
            return e.file.dup();
        } catch (ErrnoException | java.io.IOException x) {
            throw new FileNotFoundException(x.getMessage());
        }
    }
    @Override public Cursor query(Uri uri, String[] wanted, String s, String[] a, String o) {
        if (wanted == null) wanted = new String[] {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_SIZE,
                Document.COLUMN_MIME_TYPE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS};
        MatrixCursor c = new MatrixCursor(wanted);
        try {
            Entry e = entry(uri);
            android.system.StructStat stat = Os.fstat(e.file.getFileDescriptor());
            MatrixCursor.RowBuilder row = c.newRow();
            for (String column : wanted) switch (column) {
                case Document.COLUMN_DOCUMENT_ID: row.add(uri.getPathSegments().get(1)); break;
                case Document.COLUMN_DISPLAY_NAME: row.add(e.name); break;
                case Document.COLUMN_SIZE: row.add(stat.st_size); break;
                case Document.COLUMN_MIME_TYPE: row.add(type(e.name)); break;
                case Document.COLUMN_LAST_MODIFIED: row.add(stat.st_mtime * 1000); break;
                case Document.COLUMN_FLAGS: row.add(e.write ? Document.FLAG_SUPPORTS_WRITE : 0); break;
                case "_data": row.add(path(e, stat)); break;
                default: row.add(null);
            }
        } catch (FileNotFoundException | ErrnoException e) {
            android.util.Log.w("AXE", "AXE_NO_FILE " + e.getMessage());
        }
        return c;
    }
    /**
     * Music and videos have a path on Android, and players ask for it. Others go
     * without: an app that has a path might try to save there. It works only in
     * the process that holds the file.
     */
    private static String path(Entry e, android.system.StructStat stat) {
        String type = type(e.name);
        boolean plays = type.startsWith("audio/") || type.startsWith("video/");
        return plays && android.os.Binder.getCallingPid() == android.os.Process.myPid() ? Gallery.path(e, stat) : null;
    }
    @Override public Uri insert(Uri uri, ContentValues v) { return null; }
    @Override public int delete(Uri uri, String s, String[] a) { return 0; }
    @Override public int update(Uri uri, ContentValues v, String s, String[] a) { return 0; }
}
