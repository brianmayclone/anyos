package android.system;
import java.io.FileDescriptor;
public class Os {
    public static class Stat { public long st_size = 8; }
    public static Stat fstat(FileDescriptor fd) { return new Stat(); }
    public static void close(FileDescriptor fd) {}
    public static int pread(FileDescriptor fd, byte[] buf, int off, int len, long pos) {
        if (len != 4 || off != 0 || (pos != 0 && pos != 4)) throw new AssertionError();
        buf[0] = (byte)(pos == 0 ? 1 : 2);
        buf[3] = -1;
        return len;
    }
}
