package org.anyos.axe;

import android.util.Log;
import java.io.*;

/**
 * Data of an app from the first versions of AXE, which kept it in one sealed
 * archive. The desktop puts the open archive beside the data, see
 * store_import.rs. The app finds its files and keys as if it had made them here.
 */
final class Saved {
    private static final File ARCHIVE = new File("/data/axe-import"), DONE = new File("/data/axe-imported");
    private static final int MAGIC = 0x41584531, KEYS = 16, FILES = 256, SIZE = 8 << 20;
    private static final String DEVICE = "device/";

    static void take(android.content.pm.ApplicationInfo app) throws IOException {
        if (!ARCHIVE.exists()) return;
        // An import that was cut off begins again and replaces its own files.
        try (DataInputStream in = new DataInputStream(new BufferedInputStream(new FileInputStream(ARCHIVE)))) {
            if (in.readInt() != MAGIC) throw new IOException("Unknown archive");
            int keys = in.readInt();
            if (keys < 0 || keys > KEYS) throw new IOException("Too many keys");
            for (int i = 0; i < keys; i++) {
                String alias = in.readUTF();
                long created = in.readLong();
                byte[] secret = new byte[32];
                in.readFully(secret);
                Keystore.adopt(alias, created, secret);
            }
            int files = 0;
            for (String name; !(name = in.readUTF()).isEmpty(); files++) {
                int size = in.readInt();
                if (files == FILES || size < 0 || size > SIZE) throw new IOException("Archive too large");
                byte[] data = new byte[size];
                in.readFully(data);
                write(target(app, name), data);
            }
            Log.i("AXE", "AXE_IMPORTED " + keys + " keys, " + files + " files");
        }
        // Only now the desktop may delete the sealed archive.
        write(DONE, new byte[0]);
        if (!ARCHIVE.delete()) throw new IOException("The archive cannot be deleted");
    }

    private static File target(android.content.pm.ApplicationInfo app, String name) throws IOException {
        for (String part : name.split("/", -1))
            if (part.isEmpty() || part.equals(".") || part.equals("..")) throw new IOException("Invalid name");
        return name.startsWith(DEVICE) ? new File(app.deviceProtectedDataDir, name.substring(DEVICE.length())) : new File(app.dataDir, name);
    }
    private static void write(File file, byte[] data) throws IOException {
        file.getParentFile().mkdirs();
        try (FileOutputStream out = new FileOutputStream(file)) {
            android.system.Os.fchmod(out.getFD(), 0600);
            out.write(data);
            out.getFD().sync();
        } catch (android.system.ErrnoException e) { throw new IOException(e); }
    }
    private Saved() {}
}
