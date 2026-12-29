import android.net.LocalSocket;
import android.webkit.WebView;
import org.anyos.axe.WebPage;
import java.io.*;
import java.nio.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import static java.nio.charset.StandardCharsets.UTF_8;

public class Queued {
    static final String BASE = "https://example.test/app/";
    static final WebView view = new WebView();
    static PipedOutputStream wire;
    static void expect(boolean ok, String msg) { if (!ok) throw new AssertionError(msg); }
    static ByteBuffer report(int kind, int size) {
        return ByteBuffer.allocate(16+size).order(ByteOrder.LITTLE_ENDIAN)
            .putInt(size).putInt(kind).putInt(1).putInt(0);
    }
    static void inject(ByteBuffer buf) throws IOException {
        wire.write(buf.array());
        wire.flush();
    }
    static void request(int kind) throws Exception {
        byte[] bytes = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
        expect(bytes != null && bytes[4] == kind, "expected request " + kind + " got " + Arrays.toString(bytes));
    }
    static Runnable event(String link) throws Exception {
        byte[] uri = (BASE+link).getBytes(UTF_8);
        inject(report(7,8+uri.length).putInt(uri.length).put(uri).putInt(0));
        Runnable work = view.queue.poll(3, TimeUnit.SECONDS);
        expect(work != null, "missing event "+link);
        return work;
    }
    public static void main(String[] args) throws Exception {
        List<String> got = new ArrayList<>();
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage page = new WebPage(view, got::add, title -> {}, progress -> {}, scroll -> {}, url -> {});
        try {
            request(1);
            inject(report(0x10001,4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            Runnable old = event("old");
            page.load("second", BASE, "text/html", true);
            old.run();
            request(4);
            Runnable current = event("new");
            String next = BASE + "next";
            int limit = 1 << 20;
            // Three length fields plus two ASCII strings and a two-byte character.
            int room = limit - 12 - next.length() - "text/html".length();
            char[] chars = new char[room - 1];
            Arrays.fill(chars, 'x');
            chars[0] = '\u00e9';
            String fits = new String(chars);
            page.load(fits + "x", next, "text/html", true);
            expect(BASE.equals(page.url()), "oversized load changed URL");
            current.run();
            page.load(fits, next, "text/html", true);
            byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
            expect(sent != null && sent[4] == 4 && sent.length == limit + 16
                    && next.equals(page.url()), "exact-size load");
            page.resize(2, 2);
            request(5);
            Runnable closed = event("closed");
            page.close();
            closed.run();
            System.out.println("navigation "+got);
            expect(got.equals(Collections.singletonList(BASE+"new")), "wrong callback delivery");
            expect(view.queue.isEmpty(), "extra callbacks");
        } finally {
            page.close();
            wire.close();
        }
    }
}
