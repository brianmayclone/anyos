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
        System.out.println("Text of the app OK");
    }
}
