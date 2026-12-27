package org.anyos.axe;

import android.content.UriPermission;
import android.content.pm.ParceledListSlice;
import android.content.pm.ProviderInfo;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.FileUtils;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsProvider;
import java.io.FileNotFoundException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/**
 * Folders the user has opened for the app. An entry is named by the number of
 * the folder, its name and the path below it, "3:Notes/today.txt" for a file
 * in the folder Notes. Many apps show the name from there. anyOS carries out
 * every operation and keeps the app inside of the folder.
 */
final class Folders extends DocumentsProvider {
    static final String AUTHORITY = "org.anyos.folders";
    private static final int LIST = 1, OPEN = 2, CREATE = 3, MKDIR = 4, DELETE = 5, RENAME = 6, STAT = 7, KEEP = 8, RELEASE = 9, KEPT = 10, LIBRARY = 11, READ = 12;
    private static final String[] COLUMNS = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_SIZE,
            Document.COLUMN_MIME_TYPE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS};

    private static final class Answer {
        final String text;
        final ParcelFileDescriptor file;
        Answer(String t, ParcelFileDescriptor f) { text = t; file = f; }
    }
    private static final Map<Integer, CompletableFuture<Answer>> waiting = new HashMap<>();
    private static int next;
    private static Folders instance;

    static void answered(int request, boolean ok, String text, int fd) {
        ParcelFileDescriptor file = fd < 0 ? null : ParcelFileDescriptor.adoptFd(fd);
        CompletableFuture<Answer> f;
        synchronized (waiting) { f = waiting.remove(request); }
        if (f == null || !f.complete(ok ? new Answer(text, file) : null)) FileUtils.closeQuietly(file);
    }
    /** Files of the user of one kind, a line for each. The user is asked and may take some time. */
    static String[] library(String kind) throws FileNotFoundException { return ask(LIBRARY, "0:", kind, 600).text.split("\u001e"); }
    static ParcelFileDescriptor read(String path) throws FileNotFoundException {
        Answer a = ask(READ, "0:" + path, "");
        if (a.file == null) throw new FileNotFoundException("The file could not be opened.");
        return a.file;
    }
    /** A file the app kept, open for changes if the user allowed them. Null if it is gone. */
    static Documents.Entry reopen(String id) {
        for (String mode : new String[] {"w", ""}) try {
            Answer a = ask(OPEN, id, mode);
            if (a.file != null) return new Documents.Entry(a.file, a.text, mode.equals("w"));
        } catch (FileNotFoundException e) { /* Perhaps only for reading. */ }
        return null;
    }
    private static Answer ask(int operation, String id, String argument) throws FileNotFoundException { return ask(operation, id, argument, 30); }
    private static Answer ask(int operation, String id, String argument, int seconds) throws FileNotFoundException {
        int colon = id.indexOf(':'), slash = id.indexOf('/'), request;
        // The name of a folder is only for the app, anyOS knows it by its number.
        String below = operation == LIBRARY || operation == READ ? id.substring(colon + 1) : slash < 0 ? "" : id.substring(slash + 1);
        CompletableFuture<Answer> f = new CompletableFuture<>();
        synchronized (waiting) { waiting.put(request = ++next, f); }
        try {
            byte[] text = (below + "\u001f" + argument).getBytes(StandardCharsets.UTF_8);
            Host.send(Host.FOLDER, ByteBuffer.allocate(12 + text.length).order(ByteOrder.LITTLE_ENDIAN)
                    .putInt(request).putInt(operation).putInt(Integer.parseInt(id.substring(0, Math.max(colon, 0)))).put(text).array());
            Answer a = f.get(seconds, TimeUnit.SECONDS);
            if (a != null) return a;
        } catch (NumberFormatException | ExecutionException | TimeoutException e) {
            android.util.Log.w("AXE", "AXE_FOLDER " + e);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } finally {
            synchronized (waiting) { waiting.remove(request); }
        }
        throw new FileNotFoundException("This is not possible in this folder.");
    }

    static ProviderInfo info() {
        ProviderInfo info = new ProviderInfo();
        info.authority = AUTHORITY;
        info.name = "org.anyos.axe.Folders";
        info.packageName = "android";
        info.exported = true;
        info.grantUriPermissions = true;
        info.readPermission = info.writePermission = android.Manifest.permission.MANAGE_DOCUMENTS;
        info.applicationInfo = Packages.system();
        return info;
    }
    static synchronized android.app.ContentProviderHolder holder() {
        ProviderInfo info = info();
        if (instance == null) {
            instance = new Folders();
            instance.attachInfo(android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
        }
        android.app.ContentProviderHolder h = new android.app.ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }

    /** What an app may still open after it was started again. */
    static final class Grants {
        void takePersistableUriPermission(Uri uri, int flags, String pkg, int user) { change(KEEP, uri); }
        void releasePersistableUriPermission(Uri uri, int flags, String pkg, int user) { change(RELEASE, uri); }
        ParceledListSlice getUriPermissions(String pkg, boolean incoming, boolean persisted) {
            ArrayList<UriPermission> out = new ArrayList<>();
            try {
                if (incoming && Processes.first()) for (String id : ask(KEPT, "0:", "").text.split("\u001e"))
                    if (!id.isEmpty()) {
                        String[] file = id.split("\u001f");
                        boolean single = file.length == 3;
                        out.add(new UriPermission(single ? DocumentsContract.buildDocumentUri(Documents.AUTHORITY, file[0] + ":" + file[1])
                                : DocumentsContract.buildTreeDocumentUri(AUTHORITY, file[0] + ":" + file[1]),
                                android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION
                                | (single && file[2].equals("0") ? 0 : android.content.Intent.FLAG_GRANT_WRITE_URI_PERMISSION), 1));
                    }
            } catch (FileNotFoundException e) {
                android.util.Log.w("AXE", "AXE_NO_FOLDERS");
            }
            if (incoming) Shared.list(out);
            return new ParceledListSlice<>(out);
        }
        private static void change(int operation, Uri uri) {
            if (Shared.AUTHORITY.equals(uri.getAuthority())) {
                if (DocumentsContract.isTreeUri(uri)) Shared.keep(uri, operation == KEEP);
                return;
            }
            boolean single = Documents.AUTHORITY.equals(uri.getAuthority());
            if (!single && !AUTHORITY.equals(uri.getAuthority()) || !Processes.first()) return;
            try {
                String id = single ? uri.getLastPathSegment() : DocumentsContract.getTreeDocumentId(uri);
                ask(operation, single ? id.substring(0, id.indexOf(':') + 1) : id, "");
            } catch (FileNotFoundException e) {
                throw new SecurityException("No permission for this " + (single ? "file." : "folder."));
            }
        }
    }

    private static void add(MatrixCursor c, String id, String[] entry) {
        boolean folder = entry[1].equals("1"), top = id.indexOf('/') < 0;
        MatrixCursor.RowBuilder row = c.newRow();
        for (String column : c.getColumnNames()) switch (column) {
            case Document.COLUMN_DOCUMENT_ID: row.add(id); break;
            case Document.COLUMN_DISPLAY_NAME: row.add(entry[0]); break;
            case Document.COLUMN_SIZE: row.add(folder ? null : Long.valueOf(entry[2])); break;
            case Document.COLUMN_MIME_TYPE: row.add(folder ? Document.MIME_TYPE_DIR : Documents.type(entry[0])); break;
            case Document.COLUMN_LAST_MODIFIED: row.add(Long.parseLong(entry[3]) * 1000); break;
            case Document.COLUMN_FLAGS: row.add((folder ? Document.FLAG_DIR_SUPPORTS_CREATE : Document.FLAG_SUPPORTS_WRITE)
                    | (top ? 0 : Document.FLAG_SUPPORTS_DELETE | Document.FLAG_SUPPORTS_RENAME)); break;
            default: row.add(null);
        }
    }
    private static String below(String folder, String name) {
        return folder + "/" + name;
    }
    private static String parent(String id) {
        int slash = id.lastIndexOf('/');
        return slash < 0 ? id : id.substring(0, slash);
    }

    @Override public boolean onCreate() { return true; }
    @Override public Cursor queryRoots(String[] columns) { return new MatrixCursor(columns == null ? new String[0] : columns); }
    @Override public Cursor queryDocument(String id, String[] columns) throws FileNotFoundException {
        MatrixCursor c = new MatrixCursor(columns == null ? COLUMNS : columns);
        add(c, id, ask(STAT, id, "").text.split("[\u001e\u001f]"));
        return c;
    }
    @Override public Cursor queryChildDocuments(String folder, String[] columns, String order) throws FileNotFoundException {
        MatrixCursor c = new MatrixCursor(columns == null ? COLUMNS : columns);
        for (String line : ask(LIST, folder, "").text.split("\u001e")) {
            String[] entry = line.split("\u001f");
            if (entry.length == 4) add(c, below(folder, entry[0]), entry);
        }
        return c;
    }
    @Override public ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal s) throws FileNotFoundException {
        boolean write = !mode.equals("r");
        Answer a = ask(OPEN, id, write ? "w" : "r");
        if (a.file == null) throw new FileNotFoundException("The file could not be opened.");
        try {
            return Documents.open(new Documents.Entry(a.file, a.text, write), mode);
        } finally {
            FileUtils.closeQuietly(a.file);
        }
    }
    @Override public String createDocument(String folder, String type, String name) throws FileNotFoundException {
        boolean dir = Document.MIME_TYPE_DIR.equals(type);
        name = FileUtils.buildValidFatFilename(name);
        if (!dir) {
            String[] parts = FileUtils.splitFileName(type, name);
            name = parts[1].isEmpty() ? parts[0] : parts[0] + "." + parts[1];
        }
        return below(folder, ask(dir ? MKDIR : CREATE, folder, name).text);
    }
    @Override public void deleteDocument(String id) throws FileNotFoundException { ask(DELETE, id, ""); }
    @Override public String renameDocument(String id, String name) throws FileNotFoundException {
        return below(parent(id), ask(RENAME, id, FileUtils.buildValidFatFilename(name)).text);
    }
    @Override public boolean isChildDocument(String folder, String id) {
        return id.equals(folder) || id.startsWith(folder + "/");
    }
    @Override public DocumentsContract.Path findDocumentPath(String folder, String id) {
        List<String> path = new ArrayList<>();
        for (String at = id; ; at = parent(at)) {
            path.add(0, at);
            if (at.indexOf('/') < 0 || at.equals(folder)) break;
        }
        return new DocumentsContract.Path(null, path);
    }
}
