package org.anyos.axe;

import android.content.Intent;
import android.content.pm.ProviderInfo;
import android.content.UriPermission;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.FileUtils;
import android.provider.DocumentsContract;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;

/**
 * The shared storage of the app as documents, under the name it has on every
 * device. The app may use this folder of its own without a question. Some apps
 * let the user choose a folder there and then insist on its address.
 */
final class Shared extends com.android.internal.content.FileSystemProvider {
    static final String AUTHORITY = "com.android.externalstorage.documents";
    private static final String VOLUME = "primary:";
    private static final File ROOT = new File("/data/media/0");
    /** Folders the app wants to keep, one in a line. */
    private static final File KEPT = new File("/data/media/kept");
    private static Shared instance;

    static ProviderInfo info() {
        ProviderInfo info = Folders.info();
        info.authority = AUTHORITY;
        info.name = "org.anyos.axe.Shared";
        return info;
    }
    static synchronized android.app.ContentProviderHolder holder() {
        ProviderInfo info = info();
        if (instance == null) {
            // It wants a thread with a message loop, this one may have none.
            android.os.HandlerThread t = new android.os.HandlerThread("axe-shared");
            t.start();
            java.util.concurrent.FutureTask<Shared> made = new java.util.concurrent.FutureTask<>(() -> {
                Shared s = new Shared();
                s.attachInfo(android.app.ActivityThread.currentActivityThread().getSystemContext(), info);
                return s;
            });
            new android.os.Handler(t.getLooper()).post(made);
            try {
                instance = made.get();
            } catch (InterruptedException | java.util.concurrent.ExecutionException e) {
                throw new IllegalStateException(e);
            }
        }
        android.app.ContentProviderHolder h = new android.app.ContentProviderHolder(info);
        h.provider = instance.getIContentProvider();
        h.noReleaseNeeded = true;
        return h;
    }

    /** The folder an app asks for, if it already knows which one it needs. Null if the user has to choose. */
    static Uri wanted(Intent i) {
        // Without this the address is only a proposal where to begin.
        if (!i.getBooleanExtra("android.content.extra.SHOW_ADVANCED", false)) return null;
        Uri u = i.getParcelableExtra(DocumentsContract.EXTRA_INITIAL_URI, Uri.class);
        if (u == null || !AUTHORITY.equals(u.getAuthority())) return null;
        try {
            List<String> path = u.getPathSegments();
            String id = path.contains("document") ? DocumentsContract.getDocumentId(u) : DocumentsContract.getTreeDocumentId(u);
            return file(id).isDirectory() ? DocumentsContract.buildTreeDocumentUri(AUTHORITY, id) : null;
        } catch (IllegalArgumentException | FileNotFoundException e) {
            return null;
        }
    }

    private static Set<String> kept() {
        try {
            return new TreeSet<>(Files.readAllLines(KEPT.toPath()));
        } catch (IOException e) {
            return new TreeSet<>();
        }
    }
    static synchronized void keep(Uri tree, boolean yes) {
        Set<String> all = kept();
        String id = DocumentsContract.getTreeDocumentId(tree);
        if (!(yes ? all.add(id) : all.remove(id))) return;
        try {
            Files.write(KEPT.toPath(), all, StandardCharsets.UTF_8);
        } catch (IOException e) {
            android.util.Log.w("AXE", "AXE_KEEP " + e);
        }
    }
    static synchronized void list(List<UriPermission> out) {
        for (String id : kept()) out.add(new UriPermission(DocumentsContract.buildTreeDocumentUri(AUTHORITY, id),
                Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION, 1));
    }

    /** Address of a file in this storage and the way back. */
    static Uri of(File f) throws FileNotFoundException {
        holder();
        return DocumentsContract.buildDocumentUri(AUTHORITY, instance.getDocIdForFile(f));
    }
    static String path(Uri u) throws FileNotFoundException {
        if (!AUTHORITY.equals(u.getAuthority())) throw new FileNotFoundException("This is not in the storage.");
        return file(DocumentsContract.getDocumentId(u)).getPath();
    }

    private static File file(String id) throws FileNotFoundException {
        if (!id.startsWith(VOLUME)) throw new FileNotFoundException("There is no other storage.");
        try {
            File f = new File(ROOT, id.substring(VOLUME.length())).getCanonicalFile();
            if (FileUtils.contains(ROOT.getCanonicalFile(), f)) return f;
        } catch (IOException e) { /* no such file */ }
        throw new FileNotFoundException("This is outside of the storage.");
    }

    @Override public boolean onCreate() {
        onCreate(new String[] {DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_LAST_MODIFIED,
                DocumentsContract.Document.COLUMN_FLAGS, DocumentsContract.Document.COLUMN_SIZE});
        return true;
    }
    @Override public Cursor queryRoots(String[] columns) { return new MatrixCursor(columns == null ? new String[0] : columns); }
    @Override protected File getFileForDocId(String id, boolean visible) throws FileNotFoundException { return file(id); }
    @Override protected String getDocIdForFile(File f) throws FileNotFoundException {
        try {
            String path = f.getCanonicalPath(), root = ROOT.getCanonicalPath();
            if (path.equals(root)) return VOLUME;
            if (path.startsWith(root + "/")) return VOLUME + path.substring(root.length() + 1);
        } catch (IOException e) { /* no such file */ }
        throw new FileNotFoundException("This is outside of the storage.");
    }
    // Those of the base class ask for rights that only a part of the system has.
    @Override public String createDocument(String folder, String type, String name) throws FileNotFoundException {
        File f = FileUtils.buildUniqueFile(file(folder), type, FileUtils.buildValidExtFilename(name));
        try {
            if (DocumentsContract.Document.MIME_TYPE_DIR.equals(type) ? f.mkdir() : f.createNewFile()) return changed(f);
        } catch (IOException e) { /* the same answer */ }
        throw new FileNotFoundException("The file could not be created.");
    }
    @Override public String renameDocument(String id, String name) throws FileNotFoundException {
        File from = file(id), to = FileUtils.buildUniqueFile(from.getParentFile(), FileUtils.buildValidExtFilename(name));
        if (id.equals(VOLUME) || !from.renameTo(to)) throw new FileNotFoundException("The file could not be renamed.");
        return changed(to);
    }
    @Override public void deleteDocument(String id) throws FileNotFoundException {
        File f = file(id);
        if (id.equals(VOLUME) || f.isDirectory() && !FileUtils.deleteContents(f) || !f.delete())
            throw new FileNotFoundException("The file could not be deleted.");
        changed(f);
    }
    @Override public String moveDocument(String id, String from, String to) throws FileNotFoundException {
        File old = file(id), f = FileUtils.buildUniqueFile(file(to), old.getName());
        if (id.equals(VOLUME) || !old.renameTo(f)) throw new FileNotFoundException("The file could not be moved.");
        changed(old);
        return changed(f);
    }
    private String changed(File f) throws FileNotFoundException {
        getContext().getContentResolver().notifyChange(buildNotificationUri(getDocIdForFile(f.getParentFile())), null, false);
        return getDocIdForFile(f);
    }
    @Override protected Uri buildNotificationUri(String id) { return DocumentsContract.buildChildDocumentsUri(AUTHORITY, id); }
}
