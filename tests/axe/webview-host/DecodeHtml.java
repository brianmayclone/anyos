import java.util.Arrays;
import java.util.Base64;
import java.util.Objects;
import org.anyos.axe.WebPage;

public class DecodeHtml {
    private static void check(String encoded, String expected) {
        if (!Objects.equals(WebPage.decodeHtml(encoded), expected)) {
            throw new AssertionError("Unexpected HTML result for " +
                    (encoded == null || encoded.length() < 30 ? encoded : encoded.length() + " characters"));
        }
    }

    public static void main(String[] args) {
        check("", "");
        check(" \tY\rQ=\n= ", "a");
        check("Pz8/Pj4+", "???>>>");
        check("4oKs", "\u20ac");
        for (String invalid : new String[]{null, "A", "A===", "YQ==YQ==", "YQ!=", "Pz8_Pj4-",
                "Y\fQ==", "Y\u00a0Q=="}) {
            check(invalid, null);
        }
        // Invalid byte, overlong slash, surrogate and truncated three-byte sequence.
        for (String invalid : new String[]{"/w==", "wK8=", "7aCA", "4oI="}) {
            check(invalid, null);
        }

        int limit = 1 << 20;
        char[] spaces = new char[2 * limit - 4];
        Arrays.fill(spaces, ' ');
        String encoded = "YQ==" + new String(spaces);
        check(encoded, "a");
        check(encoded + " ", null);

        // The extra byte leaves the encoded length unchanged.
        byte[] bytes = new byte[limit + 1];
        check(Base64.getEncoder().encodeToString(Arrays.copyOf(bytes, limit)), new String(new char[limit]));
        check(Base64.getEncoder().encodeToString(bytes), null);
        System.out.println("Base64 HTML, strict UTF-8 and size limits OK");
    }
}
