package org.anyos.axe.web;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;
import org.anyos.axe.WebPage;

/** Decides which pages are text that can be shown as it is, without scripts and without a network. */
public final class Text {
    /** Less than one message of the service may hold, with three bytes for a letter. */
    private static final int LONGEST = 300_000;
    private static final int FLAGS = Pattern.CASE_INSENSITIVE | Pattern.DOTALL;
    private static final Pattern SCRIPT = Pattern.compile("<script\\b", FLAGS);
    /** What nobody reads: comments, styles, the head, tags, spaces. */
    private static final Pattern UNREAD = Pattern.compile(
            "<!--.*?-->|<(style|title|noscript|iframe|video|audio|object)\\b.*?</\\1\\s*>|<[^>]*>|&nbsp;|[\\s\\u00a0]+", FLAGS);
    private static final Pattern FOREIGN = Pattern.compile("<(img|iframe|video|audio|object|embed|frame)\\b", FLAGS);

    private static final Pattern HTML_URL = Pattern.compile(
            "data:text/html(?:;charset=utf-8)?(;base64)?,", Pattern.CASE_INSENSITIVE);

    /** Only explicit HTML. Keep fragments out of the document and literal plus signs intact. */
    public static String dataUrl(String address) {
        if (address == null || address.length() > 2 * 1024 * 1024) return null;
        java.util.regex.Matcher header = HTML_URL.matcher(address);
        if (!header.lookingAt()) return null;
        int end = address.indexOf('#', header.end());
        String body = decode(address.substring(header.end(), end < 0 ? address.length() : end));
        return header.group(1) == null ? body : WebPage.decodeHtml(body);
    }

    private Text() {}

    /** @param scripts the app allows them, so the page may need its own */
    public static boolean enough(String page, boolean scripts) {
        if (page.length() > LONGEST || scripts && SCRIPT.matcher(page).find()) return false;
        // Only pictures or a film from elsewhere: an empty page would explain nothing.
        return !UNREAD.matcher(page).replaceAll("").isEmpty() || !FOREIGN.matcher(page).find();
    }

    /** The data of a "data:" address, as loadData takes it. A lone % stays as it is. */
    public static String decode(String data) {
        if (data.indexOf('%') < 0) return data;
        StringBuilder all = new StringBuilder(data.length());
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        for (int i = 0; i < data.length(); i++) {
            int high = data.charAt(i) == '%' && i + 2 < data.length() ? Character.digit(data.charAt(i + 1), 16) : -1;
            int low = high < 0 ? -1 : Character.digit(data.charAt(i + 2), 16);
            if (low >= 0) {
                bytes.write(high << 4 | low);
                i += 2;
                continue;
            }
            flush(bytes, all);
            all.append(data.charAt(i));
        }
        flush(bytes, all);
        return all.toString();
    }

    private static void flush(ByteArrayOutputStream bytes, StringBuilder all) {
        if (bytes.size() == 0) return;
        all.append(new String(bytes.toByteArray(), StandardCharsets.UTF_8));
        bytes.reset();
    }
}
