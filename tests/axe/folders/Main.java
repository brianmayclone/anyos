package org.anyos.test.folders;

import android.app.Activity;
import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.util.Log;
import android.widget.TextView;
import java.io.*;
import java.util.*;

/** Uses a folder of the user in every way the Android interface offers. */
public class Main extends Activity {
    TextView view;
    ContentResolver r;
    int checks;
    void check(boolean ok, String what) {
        checks++;
        Log.i("FOLDER", (ok ? "ok " : "FAILED ") + what);
        if (!ok) throw new IllegalStateException(what);
    }
    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        view = new TextView(this);
        view.setTextSize(20);
        view.setText("Folder test");
        setContentView(view);
        r = getContentResolver();
        List<UriPermission> kept = r.getPersistedUriPermissions();
        Log.i("FOLDER", "kept " + kept.size());
        if (kept.isEmpty()) startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 7);
        else run(kept.get(0).getUri(), true);
    }
    @Override public void onActivityResult(int q, int code, Intent data) {
        Log.i("FOLDER", "result " + code + " " + data);
        if (code != RESULT_OK) { view.setText("Nothing was chosen"); return; }
        if (q != 7) { single(q, data.getData()); return; }
        r.takePersistableUriPermission(data.getData(), 3);
        run(data.getData(), false);
    }
    Map<String, Uri> list(Uri dir) {
        Map<String, Uri> out = new TreeMap<>();
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(dir, DocumentsContract.getDocumentId(dir));
        try (Cursor c = r.query(children, new String[] {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME}, null, null, null)) {
            while (c.moveToNext()) out.put(c.getString(1), DocumentsContract.buildDocumentUriUsingTree(dir, c.getString(0)));
        }
        return out;
    }
    String field(Uri u, String column) {
        try (Cursor c = r.query(u, new String[] {column}, null, null, null)) { return c.moveToFirst() ? c.getString(0) : null; }
    }
    String read(Uri u) throws IOException {
        try (InputStream in = r.openInputStream(u)) { return new String(in.readAllBytes(), "UTF-8"); }
    }
    void write(Uri u, String text, String mode) throws IOException {
        try (OutputStream out = r.openOutputStream(u, mode)) { out.write(text.getBytes("UTF-8")); }
    }
    boolean refused(Uri root, String id) {
        Uri u = DocumentsContract.buildDocumentUriUsingTree(root, id);
        try (InputStream in = r.openInputStream(u)) { return in == null; } catch (Exception e) { return true; }
    }
    /** First a file is saved, then the same one is opened. */
    void single(int step, Uri file) {
        try {
            if (step == 8) {
                write(file, "eine einzelne Datei", "w");
                check(read(file).equals("eine einzelne Datei"), "saved");
                startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("text/plain"), 9);
            } else {
                check(read(file).equals("eine einzelne Datei") && "Einzeln.txt".equals(field(file, Document.COLUMN_DISPLAY_NAME)), "opened");
                view.setText("Saved and opened");
                Log.i("FOLDER", "FOLDER_FILE_OK");
            }
        } catch (Exception e) {
            Log.e("FOLDER", "FOLDER_TEST_FAILED", e);
            view.setText("Failed: " + e.getMessage());
        }
    }
    void run(Uri tree, boolean again) {
        try {
            Uri root = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
            check(DocumentsContract.isDocumentUri(this, root), "is a document " + root);
            Log.i("FOLDER", "name " + field(root, Document.COLUMN_DISPLAY_NAME) + " holds " + list(root).keySet());
            check(Document.MIME_TYPE_DIR.equals(r.getType(root)), "is a folder");
            // Apps show the part after the colon as the name of the folder.
            check(tree.getLastPathSegment().endsWith(":" + field(root, Document.COLUMN_DISPLAY_NAME)), "named in its address");
            Uri dir;
            if (again) {
                dir = list(root).get("Größe");
                check(dir != null && read(list(dir).get("Notiz.txt")).equals("eins zwei drei"), "still there after a new start");
                check(DocumentsContract.deleteDocument(r, dir) && !list(root).containsKey("Größe"), "deleted with its content");
                r.releasePersistableUriPermission(tree, 3);
                check(r.getPersistedUriPermissions().isEmpty(), "given back");
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("text/plain").putExtra(Intent.EXTRA_TITLE, "Einzeln.txt"), 8);
            } else {
                dir = DocumentsContract.createDocument(r, root, Document.MIME_TYPE_DIR, "Größe");
                check(dir != null && list(root).containsKey("Größe"), "folder created");
                Uri file = DocumentsContract.createDocument(r, dir, "text/plain", "Notiz");
                check("Notiz.txt".equals(field(file, Document.COLUMN_DISPLAY_NAME)), "file with its extension");
                write(file, "eins zwei und noch viel mehr", "w");
                write(file, "eins zwei", "wt");
                check(read(file).equals("eins zwei"), "written shorter");
                write(file, " drei", "wa");
                check(read(file).equals("eins zwei drei") && "14".equals(field(file, Document.COLUMN_SIZE)), "appended");
                check(Math.abs(Long.parseLong(field(file, Document.COLUMN_LAST_MODIFIED)) - System.currentTimeMillis()) < 86400000L, "time");
                Uri second = DocumentsContract.createDocument(r, dir, "text/plain", "Notiz.txt");
                check("Notiz (1).txt".equals(field(second, Document.COLUMN_DISPLAY_NAME)), "name in use");
                second = DocumentsContract.renameDocument(r, second, "Bild.png");
                check(list(dir).keySet().toString().equals("[Bild.png, Notiz.txt]") && "image/png".equals(r.getType(second)), "renamed");
                byte[] big = new byte[3 << 20];
                new Random(1).nextBytes(big);
                try (OutputStream out = r.openOutputStream(second, "wt")) { out.write(big); }
                try (InputStream in = r.openInputStream(second)) { check(Arrays.equals(in.readAllBytes(), big), "three megabytes"); }
                check(DocumentsContract.deleteDocument(r, second) && list(dir).size() == 1, "deleted");
                long start = System.nanoTime();
                for (int i = 0; i < 100; i++) DocumentsContract.createDocument(r, dir, "text/plain", "f" + i);
                long made = System.nanoTime();
                check(list(dir).size() == 101, "a hundred files");
                Log.i("FOLDER", "create " + (made - start) / 100000000 + " ms each, list " + (System.nanoTime() - made) / 1000000 + " ms");
                for (Map.Entry<String, Uri> e : list(dir).entrySet()) if (e.getKey().startsWith("f")) DocumentsContract.deleteDocument(r, e.getValue());
                String top = DocumentsContract.getTreeDocumentId(tree);
                for (String bad : new String[] {"..", "../passwd", "Größe/../../passwd", "/System/etc/passwd", "Größe//Notiz.txt", "."})
                    check(refused(root, top + "/" + bad), "refused " + bad);
                check(refused(root, "99:Notiz.txt"), "refused another folder");
            }
            view.setText("All " + checks + " checks passed");
            Log.i("FOLDER", "FOLDER_TEST_OK " + checks);
        } catch (Exception e) {
            Log.e("FOLDER", "FOLDER_TEST_FAILED", e);
            view.setText("Failed: " + e.getMessage());
        }
    }
}
