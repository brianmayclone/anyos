// SPDX-License-Identifier: MIT
// Run in a disposable guest with java /opt/java_runtime.java.
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.nio.ByteBuffer;
import java.nio.channels.FileChannel;
import java.nio.channels.SelectionKey;
import java.nio.channels.Selector;
import java.nio.channels.SocketChannel;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Arrays;
import java.util.concurrent.TimeUnit;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

class RuntimeCheck {
    private static void storage(byte[] payload) throws Exception {
        var path = Files.createTempFile("lxe-runtime-", ".zip");
        try {
            try (var out = new ZipOutputStream(Files.newOutputStream(path))) {
                out.putNextEntry(new ZipEntry("probe"));
                out.write(payload);
                out.closeEntry();
            }
            try (var file = FileChannel.open(path, StandardOpenOption.READ)) {
                if (file.map(FileChannel.MapMode.READ_ONLY, 0, 4).getInt() != 0x504b0304)
                    throw new AssertionError("mapped header mismatch");
            }
            try (var zip = new ZipFile(path.toFile());
                 var in = zip.getInputStream(zip.getEntry("probe"))) {
                if (!Arrays.equals(in.readAllBytes(), payload))
                    throw new AssertionError("archive content mismatch");
            }
        } finally {
            Files.delete(path);
        }
        System.out.println("LXE_JAVA_ARCHIVE_OK");
    }

    private static void loopback(byte[] payload) throws Exception {
        var local = InetAddress.getByAddress(new byte[] {127, 0, 0, 1});
        try (var server = new ServerSocket(0, 1, local); var channel = SocketChannel.open()) {
            var client = channel.socket();
            server.setSoTimeout(5000);
            client.connect(new InetSocketAddress(local, server.getLocalPort()), 5000);
            client.setSoTimeout(5000);
            try (var peer = server.accept()) {
                peer.setSoTimeout(5000);
                client.getOutputStream().write(payload);
                var input = new DataInputStream(peer.getInputStream());
                byte[] received = new byte[payload.length];
                input.readFully(received);
                if (!Arrays.equals(payload, received))
                    throw new AssertionError("TCP payload changed");
                try (var selector = Selector.open()) {
                    channel.configureBlocking(false);
                    var key = channel.register(selector, SelectionKey.OP_READ);
                    new DataOutputStream(peer.getOutputStream()).writeInt(received.length);
                    long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(5);
                    while (selector.select(500) == 0) {
                        if (System.nanoTime() >= deadline)
                            throw new AssertionError("no TCP readiness notification");
                    }
                    if (!key.isReadable()) throw new AssertionError("unexpected readiness event");
                }
                channel.configureBlocking(true);
                if (new DataInputStream(client.getInputStream()).readInt() != payload.length)
                    throw new AssertionError("TCP response changed");
            }
        }
        System.out.println("LXE_JAVA_LOOPBACK_OK");
    }

    public static void main(String[] args) throws Exception {
        System.out.println("LXE Java feature " + Runtime.version().feature());
        // A native directory may be listable while a wrong stat/access mode
        // still prevents the JDK from reading its own policy files.
        var conf = Path.of(System.getProperty("java.home"), "conf", "security");
        if (!Files.isDirectory(conf) || !Files.isReadable(conf) ||
                !Files.isReadable(conf.resolve("java.security")))
            throw new AssertionError("JDK configuration is not readable");
        javax.net.ssl.SSLContext.getDefault();
        System.out.println("LXE_JAVA_TLS_INIT_OK");
        var buffer = ByteBuffer.allocate(8192);
        while (buffer.hasRemaining()) buffer.putInt(buffer.position());
        var job = new java.util.concurrent.FutureTask<byte[]>(() -> buffer.array());
        Thread.startVirtualThread(job);
        var data = job.get(10, TimeUnit.SECONDS);
        System.out.println("LXE_JAVA_VTHREAD_OK");
        storage(data);
        loopback(data);
    }
}
