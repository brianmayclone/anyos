package org.anyos.test.share;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.FileNotFoundException;

public class Files extends ContentProvider {
    private File file(Uri u) { return new File(getContext().getCacheDir(), u.getLastPathSegment()); }
    @Override public boolean onCreate() { return true; }
    // Without a name at the end: AXE has to add ".txt" itself.
    @Override public String getType(Uri u) { return "text/plain"; }
    @Override public ParcelFileDescriptor openFile(Uri u, String mode) throws FileNotFoundException {
        return ParcelFileDescriptor.open(file(u), ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) {
        MatrixCursor c = new MatrixCursor(new String[] {"_display_name", "_size"});
        c.addRow(new Object[] {u.getLastPathSegment(), file(u).length()});
        return c;
    }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int delete(Uri u, String s, String[] a) { return 0; }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}
