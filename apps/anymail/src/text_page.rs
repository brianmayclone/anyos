//! Shows a message without formatting as a page: the font of the interface,
//! lines that wrap, addresses that can be clicked.

use alloc::string::String;

/// Longer messages stay in the text view, which only draws visible lines.
const LIMIT: usize = 256 * 1024;

/// The page for a plain message, `None` for an empty or a very long one.
pub(crate) fn from_text(text: &str) -> Option<String> {
    if text.trim().is_empty() || text.len() > LIMIT {
        return None;
    }
    let mut page = String::with_capacity(text.len() + 256);
    page.push_str(
        "<html><body style=\"margin:16px 20px;font-family:sans-serif;font-size:14px;line-height:1.5\">\
         <div style=\"white-space:pre-wrap;overflow-wrap:anywhere\">",
    );
    let mut rest = text;
    while let Some(at) = next_address(rest) {
        let (before, link) = rest.split_at(at);
        let link = &link[..address_end(link)];
        escape(before, &mut page);
        if link.ends_with("://") {
            // Only "https://" without a name behind it.
            escape(link, &mut page);
            rest = &rest[at + link.len()..];
            continue;
        }
        page.push_str("<a href=\"");
        escape(link, &mut page);
        page.push_str("\">");
        escape(link, &mut page);
        page.push_str("</a>");
        rest = &rest[at + link.len()..];
    }
    escape(rest, &mut page);
    page.push_str("</div></body></html>");
    Some(page)
}

fn next_address(text: &str) -> Option<usize> {
    let https = text.find("https://");
    let http = text.find("http://");
    https.into_iter().chain(http).min()
}

/// An address ends at white space or a bracket. The mark at the end of a
/// sentence does not belong to it.
fn address_end(text: &str) -> usize {
    let end = text
        .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | ')' | ']' | '}'))
        .unwrap_or(text.len());
    text[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']).len()
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => {}
            _ => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        let page = from_text(text).unwrap();
        let start = page.find("anywhere\">").unwrap() + 10;
        String::from(&page[start..page.len() - "</div></body></html>".len()])
    }

    #[test]
    fn markup_stays_text() {
        assert_eq!(body("a <b>&\"c\"\r\nd"), "a &lt;b&gt;&amp;&quot;c&quot;\nd");
        assert_eq!(body("<script>x</script>"), "&lt;script&gt;x&lt;/script&gt;");
    }

    #[test]
    fn addresses_become_links() {
        assert_eq!(body("Siehe https://a.example/ä?x=1&y=2."),
            "Siehe <a href=\"https://a.example/ä?x=1&amp;y=2\">https://a.example/ä?x=1&amp;y=2</a>.");
        assert_eq!(body("<http://a.example>, http://b.example/"),
            "&lt;<a href=\"http://a.example\">http://a.example</a>&gt;, <a href=\"http://b.example/\">http://b.example/</a>");
        assert_eq!(body("javascript:alert(1) https://\"onclick=x"),
            "javascript:alert(1) https://&quot;onclick=x");
    }

    #[test]
    fn empty_and_long_messages_stay_in_the_text_view() {
        assert!(from_text(" \r\n").is_none());
        assert!(from_text(&"a".repeat(LIMIT + 1)).is_none());
    }
}
