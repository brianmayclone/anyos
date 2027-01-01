import android.net.LocalSocket;
import org.anyos.axe.WebPage;
import java.io.PipedOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.TimeUnit;
import static java.nio.charset.StandardCharsets.UTF_8;

public class Titles extends Queued {
    static void state(String url, String title, int scroll, int progress) throws Exception {
        state(url, title, scroll, progress, 1200);
    }

    static void state(String url, String title, int scroll, int progress, int height) throws Exception {
        byte[] address = url.getBytes(UTF_8), text = title.getBytes(UTF_8);
        inject(report(2, 36 + address.length + text.length)
                .putInt(address.length).put(address).putInt(text.length).put(text)
                .putInt(progress).putInt(0).putInt(0).putInt(0).putInt(scroll).putInt(400).putInt(height));
    }

    static Runnable next() throws Exception {
        Runnable work = view.queue.poll(3, TimeUnit.SECONDS);
        expect(work != null, "missing UI work");
        return work;
    }

    public static void main(String[] args) throws Exception {
        List<String> got = new ArrayList<>();
        List<Integer> progress = new ArrayList<>();
        List<String> events = new ArrayList<>();
        Thread ui = Thread.currentThread();
        boolean[] drained = {false};
        wire = new PipedOutputStream(LocalSocket.in);
        WebPage[] active = new WebPage[1];
        WebPage page = new WebPage(view, link -> drained[0] = link.equals(BASE + "barrier"), title -> {
            events.add("title");
            got.add(title);
        }, value -> {
            events.add("progress");
            progress.add(value);
            if (value == 77) active[0].load("replacement", BASE, "text/html", true);
        }, offset -> {
            expect(Thread.currentThread() == ui, "scroll outside UI thread");
            expect(offset == active[0].verticalOffset(view.getHeight()), "scroll offset");
            events.add("scroll " + offset);
            if (offset == 900) active[0].load("from scroll", BASE, "text/html", true);
        }, url -> {});
        active[0] = page;
        try {
            request(1);
            inject(report(0x10001, 4).putInt(1));
            request(2); request(11);
            expect(page.title() == null && page.progress() == 0, "initial state");
            expect(page.contentHeight() == 0, "initial height");
            page.load("first", BASE, "text/html", true);
            request(4);
            state(BASE, "Café", 0, 379);
            Runnable first = next();
            expect(got.isEmpty() && page.title() == null, "title delivered before UI dispatch");
            expect(page.progress() == 0 && progress.isEmpty(), "progress before UI dispatch");
            expect(page.contentHeight() == 0, "height before UI dispatch");
            expect(events.isEmpty(), "callback before UI dispatch");
            first.run();
            expect(page.contentHeight() == 1200, "first height");
            expect(page.progress() == 37, "round down");
            expect("Café".equals(page.title()) && got.equals(Arrays.asList("Café")), "first title");

            state(BASE, "Café", 100, 371);
            state(BASE, "Changed", 100, 371);
            state(BASE, "Changed", 100, 999);
            // Every state reports the offset even if only title or progress changed.
            event("barrier").run();
            while (!drained[0]) next().run();
            expect("Changed".equals(page.title()) && got.equals(Arrays.asList("Café", "Changed")),
                    "scroll or title change " + got);

            expect(page.progress() == 99 && progress.equals(Arrays.asList(37, 99)), "progress " + progress);
            state(BASE, "Changed", 100, 999, 1560);
            next().run();
            expect(page.contentHeight() == 1560 && got.size() == 2 && progress.size() == 2,
                    "height-only change");
            expect(events.equals(Arrays.asList("scroll 0", "progress", "title", "scroll 100",
                    "scroll 100", "title", "scroll 100", "progress", "scroll 100")), "order " + events);
            events.clear();
            state(BASE, "Stale", 100, 1000);
            Runnable stale = next();
            page.load("second", BASE, "text/html", true);
            request(4);
            expect(page.progress() == 0, "reload did not reset progress");
            expect(page.contentHeight() == 0, "reload did not reset height");
            stale.run();
            expect(page.contentHeight() == 0, "stale height");
            expect(page.progress() == 0 && progress.size() == 2, "stale progress");
            expect(page.title() == null && got.size() == 2, "stale title");
            state(BASE + "other", "Wrong address", 0, 550);
            next().run();
            expect(page.title() == null && got.size() == 2, "wrong address");
            expect(page.progress() == 0 && progress.size() == 2, "wrong address progress");
            expect(page.contentHeight() == 0, "wrong address height");
            expect(events.isEmpty(), "scroll for stale state or wrong address");
            state(BASE, "Current", 0, 1000);
            next().run();
            expect("Current".equals(page.title()), "current title");
            expect(page.progress() == 100, "completion");
            expect(page.contentHeight() == 1200, "current height");
            page.load("static", BASE + "static/", "text/html", false);
            expect(page.progress() == 0, "static load progress");
            expect(page.contentHeight() == 0, "static load height");
            inject(report(0x10006, 0).putInt(12, Rejected.staticRequest()));
            next().run();
            expect("Current".equals(page.title()), "missing title after static rejection");
            expect(page.progress() == 100, "progress after static rejection");
            expect(page.contentHeight() == 1200, "height after static rejection");
            state(BASE, "Replaced during callback", 0, 770);
            next().run();
            request(4);
            expect(page.contentHeight() == 0, "height after callback replaced page");
            expect(page.title() == null && page.progress() == 0 && got.size() == 3,
                    "old title delivered after callback replaced page");
            events.clear();
            state(BASE, "Replaced during scroll", 1100, 660);
            next().run();
            request(4);
            expect(page.title() == null && page.progress() == 0, "state after scroll replaced page");
            expect(events.equals(Arrays.asList("scroll 900")), "stale callbacks after scroll " + events);
            events.clear();
            state(BASE, "Closed", 0, 0);
            Runnable closed = next();
            page.close();
            closed.run();
            expect(events.isEmpty(), "callbacks after close");
            expect(page.contentHeight() == 0, "height delivered after close");
            expect(!"Closed".equals(page.title()) && got.equals(Arrays.asList("Café", "Changed", "Current")),
                    "wrong title callbacks " + got);
            expect(progress.equals(Arrays.asList(37, 99, 100, 77)), "wrong progress callbacks " + progress);
            System.out.println("titles " + got + " progress " + progress);
        } finally {
            page.close();
            wire.close();
        }
    }
}
