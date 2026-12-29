import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public class Finished extends Titles {
    public static void main(String[] args) throws Exception {
        wire = new PipedOutputStream(LocalSocket.in);
        List<String> events = new ArrayList<>();
        WebPage[] active = new WebPage[1];
        Thread ui = Thread.currentThread();
        WebPage page = new WebPage(view, link -> {}, title -> {
            events.add(title);
            if ("Replace".equals(title)) active[0].load("new", BASE, "text/html", true);
        }, progress -> {}, scroll -> {}, url -> {
            expect(Thread.currentThread() == ui, "completion outside UI thread");
            events.add(url);
        });
        active[0] = page;
        try {
            request(1);
            inject(report(0x10001, 4).putInt(1));
            request(2); request(11);
            page.load("blank", "about:blank", "text/html", true);
            request(4);
            state("about:blank", "Blank", 0, 1000);
            next().run();
            expect(!events.contains("about:blank"), "blank completion");
            events.clear();

            page.load("first", BASE, "text/html", true);
            request(4);
            state(BASE + "other", "Other", 0, 1000);
            next().run();
            state(BASE, "Loading", 0, 999);
            next().run();
            state(BASE, "Done", 0, 1000);
            Runnable done = next();
            expect(events.equals(Arrays.asList("Loading")), "early completion " + events);
            done.run();
            state(BASE, "Done", 100, 1000);
            next().run();
            expect(events.equals(Arrays.asList("Loading", "Done", BASE)), "completion order " + events);
            events.clear();

            page.load("static", BASE + "static/", "text/html", false);
            inject(report(0x10006, 0).putInt(12, Rejected.staticRequest()));
            next().run();
            state(BASE, "Done", 200, 1000);
            next().run();
            expect(events.isEmpty(), "duplicate after rejection " + events);

            page.load("second", BASE, "text/html", true);
            request(4);
            state(BASE, "Replace", 0, 1000);
            next().run();
            request(4);
            expect(events.equals(Arrays.asList("Replace")), "stale completion " + events);
            state(BASE, "New", 0, 1000);
            next().run();
            expect(events.equals(Arrays.asList("Replace", "New", BASE)), "replacement " + events);
            System.out.println("Page completion order and replacement OK");
        } finally {
            page.close();
            wire.close();
        }
    }
}
