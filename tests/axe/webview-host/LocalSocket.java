package android.net;
import java.io.*;
import java.util.concurrent.*;
public class LocalSocket {
    public static final PipedInputStream in = new PipedInputStream();
    public static final BlockingQueue<byte[]> sent = new LinkedBlockingQueue<>();
    public void connect(LocalSocketAddress a) throws IOException {}
    public InputStream getInputStream() { return in; }
    public OutputStream getOutputStream() { return new OutputStream() {
        public void write(int v) { throw new AssertionError(); }
        public void write(byte[] bytes) { sent.add(bytes); }
    }; }
    public FileDescriptor[] getAncillaryFileDescriptors() { return new FileDescriptor[]{new FileDescriptor()}; }
    public void close() throws IOException { in.close(); }
}
