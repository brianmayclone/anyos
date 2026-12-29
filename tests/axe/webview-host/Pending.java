import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;

/** Leave 24 script callbacks pending across loss of the service or explicit close. */
public class Pending extends Queued {
    public static void main(String[] args) throws Exception {
        String mode = args[0];
        List<Integer> delivered = new ArrayList<>();
        Thread ui = Thread.currentThread();
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage page = new WebPage(view, link -> {}, title -> {}, progress -> {}, scroll -> {}, url -> {});
        try {
            request(1);
            inject(report(0x10001, 4).putInt(1));
            request(2); request(11);
            page.load("first", BASE, "text/html", true);
            request(4);
            // Cross a hash bucket boundary so numeric task order cannot mask unordered iteration.
            for (int i = 0; i < 50; i++) {
                page.evaluate("0", null);
                request(8);
            }
            int count = mode.equals("result") ? 25 : 24;
            int first = 0;
            for (int i = 0; i < count; i++) {
                int index = i;
                page.evaluate("6*7", value -> {
                    expect(Thread.currentThread() == ui, "callback outside UI");
                    String expected = index == 0 && mode.equals("result") ? "42" : "null";
                    expect(expected.equals(value), "wrong result at " + index);
                    delivered.add(index);
                });
                byte[] sent = LocalSocket.sent.poll(3, TimeUnit.SECONDS);
                expect(sent != null && sent[4] == 8, "missing script " + index);
                if (i == 0) first = ByteBuffer.wrap(sent).order(ByteOrder.LITTLE_ENDIAN).getInt(12);
            }
            if (mode.equals("result")) {
                inject(report(0x10005, 10).putInt(12, first).putInt(2).put((byte)'4').put((byte)'2').putInt(0));
                Titles.next().run();
                expect(delivered.size() == 1 && delivered.get(0) == 0, "missing first result");
            }
            if (mode.equals("eof")) wire.close();
            else page.close();
            while (delivered.size() < count) Titles.next().run();
            expect(page.isClosed(), "disconnect did not close page");
            page.close();
            expect(delivered.size() == count && view.queue.isEmpty(), "extra callbacks");
            for (int i = 0; i < count; i++) expect(delivered.get(i) == i, "out of order " + delivered);
            System.out.println(mode + " delivered 24 pending nulls in order");
        } finally {
            page.close();
            wire.close();
        }
    }
}
