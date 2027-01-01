import org.anyos.axe.web.Text;

/** Which pages of an app are shown as text, and which get the notice. */
public final class Texts {
    private static void expect(String page, boolean scripts, boolean shown) {
        if (Text.enough(page, scripts) != shown) throw new AssertionError(shown + " expected: " + page);
    }

    public static void main(String[] args) {
        expect("<html><head><style>p{}</style></head><body><p>Notes of the <a href='https://example.test'>episode</a>", false, true);
        expect("<p>Notes", true, true);
        expect("<p>Notes<img src='https://example.test/a.png'>", true, true);
        // An app without scripts never runs those of the page.
        expect("<p>Notes<script>count()</script>", false, true);
        expect("<p>Notes<SCRIPT src=app.js></script>", true, false);
        expect("<title>Film</title><!-- x --><iframe src='https://example.test/film'>none</iframe>&nbsp; ", false, false);
        expect("<img src='https://example.test/a.png'>", false, false);
        expect("<style>body{background:red}</style>", false, true);
        expect(new String(new char[300_001]).replace('\0', 'a'), false, false);
        String text = Text.decode("%3Cp%3E100% of %C3%BC%2");
        if (!text.equals("<p>100% of \u00fc%2")) throw new AssertionError(text);
        String local = Text.dataUrl("data:text/html;charset=UTF-8,%3Cp%3EC++%23%20%C3%BC#top");
        if (!"<p>C++# ü".equals(local)) throw new AssertionError(local);
        if (!"a".equals(Text.dataUrl("DATA:TEXT/HTML;BASE64,YQ%3D%3D#x"))) throw new AssertionError();
        if (!"a,b".equals(Text.dataUrl("data:text/html,a,b"))) throw new AssertionError();
        expect(Text.dataUrl("data:text/html,%3Cscript%3Edraw()%3C/script%3E"), true, false);
        for (String invalid : new String[]{null, "https://localhost/index.html", "data:,plain",
                "data:text/html", "data:text/htmlx,a", "data:text/plain,<p>hi", "data:text/html;charset=latin1,a",
                "data:text/html;base64,!", "data:text/html;base64,/w==", "javascript:data:text/html,x"}) {
            if (Text.dataUrl(invalid) != null) throw new AssertionError(invalid);
        }
        String large = "data:text/html," + new String(new char[300_001]).replace('\0', 'a');
        expect(Text.dataUrl(large), false, false);
        if (Text.dataUrl("data:text/html," + new String(new char[2 << 20])) != null) throw new AssertionError();
        System.out.println("Text of the app and HTML data URLs OK");
    }
}
