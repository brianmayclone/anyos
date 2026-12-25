//! Markdown as the simple HTML that the rich text control reads.
use alloc::{format, string::String, vec::Vec};

pub fn to_html(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    // Open lists: indentation and tag.
    let mut lists: Vec<(usize, &str)> = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let body = line.trim();
        let indent = line.len() - line.trim_start().len();
        i += 1;
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| body.starts_with(f)) {
            end(&mut out, &mut paragraph, &mut lists);
            out.push_str("<pre>");
            while i < lines.len() && !lines[i].trim().starts_with(fence) {
                out.push_str(&escaped(lines[i]));
                out.push('\n');
                i += 1;
            }
            i += 1;
            out.push_str("</pre>");
            continue;
        }
        if body.is_empty() {
            flush(&mut out, &mut paragraph);
            // A list goes on if its next entry follows.
            if lines.get(i).is_none_or(|next| entry(next.trim()).is_none() && !next.starts_with(' ')) {
                end(&mut out, &mut paragraph, &mut lists);
            }
            continue;
        }
        let level = body.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&level) && body[level..].starts_with([' ', '\t']) {
            end(&mut out, &mut paragraph, &mut lists);
            out.push_str(&format!("<h{level}>{}</h{level}>", inline(body[level..].trim().trim_end_matches('#').trim_end())));
            continue;
        }
        if rule(body) && paragraph.is_empty() {
            end(&mut out, &mut paragraph, &mut lists);
            out.push_str("<hr>");
            continue;
        }
        if let Some(quoted) = body.strip_prefix('>') {
            end(&mut out, &mut paragraph, &mut lists);
            let mut inner = String::from(quoted.strip_prefix(' ').unwrap_or(quoted));
            while let Some(more) = lines.get(i).and_then(|l| l.trim().strip_prefix('>')) {
                inner.push('\n');
                inner.push_str(more.strip_prefix(' ').unwrap_or(more));
                i += 1;
            }
            out.push_str(&format!("<blockquote>{}</blockquote>", to_html(&inner)));
            continue;
        }
        if body.contains('|') && lines.get(i).is_some_and(|next| separator(next.trim())) {
            end(&mut out, &mut paragraph, &mut lists);
            let mut rows: Vec<Vec<&str>> = Vec::from([cells(body)]);
            i += 1;
            while let Some(row) = lines.get(i).map(|l| l.trim()).filter(|l| l.contains('|')) {
                rows.push(cells(row));
                i += 1;
            }
            out.push_str(&table(&rows));
            continue;
        }
        if let Some((tag, words)) = entry(body) {
            flush(&mut out, &mut paragraph);
            while lists.last().is_some_and(|open| open.0 > indent) {
                close(&mut out, &mut lists);
            }
            if lists.last().is_none_or(|open| open.0 < indent) {
                out.push_str(&format!("<{tag}>"));
                lists.push((indent, tag));
            }
            // A longer entry goes on in the next lines.
            let mut words = String::from(words);
            while let Some(more) = lines.get(i).filter(|l| l.starts_with(' ') && !l.trim().is_empty() && entry(l.trim()).is_none()) {
                words.push(' ');
                words.push_str(more.trim());
                i += 1;
            }
            out.push_str(&format!("<li>{}</li>", inline(&words)));
            continue;
        }
        if paragraph.is_empty() {
            end(&mut out, &mut paragraph, &mut lists);
        }
        paragraph.push(line);
    }
    end(&mut out, &mut paragraph, &mut lists);
    out
}

fn flush(out: &mut String, paragraph: &mut Vec<&str>) {
    if paragraph.is_empty() {
        return;
    }
    let mut text = String::new();
    for (i, line) in paragraph.iter().enumerate() {
        text.push_str(line.trim());
        if i + 1 < paragraph.len() {
            text.push(if line.ends_with("  ") || line.ends_with('\\') { '\n' } else { ' ' });
        }
    }
    let text: Vec<String> = text.split('\n').map(|line| inline(line.trim_end_matches('\\'))).collect();
    out.push_str(&format!("<p>{}</p>", text.join("<br>")));
    paragraph.clear();
}

fn close(out: &mut String, lists: &mut Vec<(usize, &str)>) {
    if let Some((_, tag)) = lists.pop() {
        out.push_str(&format!("</{tag}>"));
    }
}

fn end(out: &mut String, paragraph: &mut Vec<&str>, lists: &mut Vec<(usize, &str)>) {
    flush(out, paragraph);
    while !lists.is_empty() {
        close(out, lists);
    }
}

fn entry(body: &str) -> Option<(&'static str, &str)> {
    if let Some(words) = ["- ", "* ", "+ "].iter().find_map(|mark| body.strip_prefix(mark)) {
        return Some(("ul", words.trim()));
    }
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &body[digits..];
    ((1..=9).contains(&digits)).then(|| rest.strip_prefix(". ").or(rest.strip_prefix(") "))).flatten().map(|words| ("ol", words.trim()))
}

fn rule(body: &str) -> bool {
    ['-', '*', '_'].iter().any(|c| body.matches(*c).count() >= 3 && body.chars().all(|b| b == *c || b == ' '))
}

fn separator(body: &str) -> bool {
    body.contains('-') && body.contains('|') && body.chars().all(|c| "|-: ".contains(c))
}

fn cells(row: &str) -> Vec<&str> {
    row.trim_matches('|').split('|').map(str::trim).collect()
}

/// In columns of the same width.
fn table(rows: &[Vec<&str>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = |c: usize| rows.iter().filter_map(|r| r.get(c)).map(|t| t.chars().count()).max().unwrap_or(0);
    let mut out = String::from("<pre>");
    for (i, row) in rows.iter().enumerate() {
        let line: Vec<String> = (0..columns).map(|c| format!("{:<1$}", row.get(c).unwrap_or(&""), width(c))).collect();
        out.push_str(&escaped(line.join("  ").trim_end()));
        out.push('\n');
        if i == 0 {
            let line: Vec<String> = (0..columns).map(|c| "─".repeat(width(c))).collect();
            out.push_str(&line.join("  "));
            out.push('\n');
        }
    }
    out + "</pre>"
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut before = ' ';
    while let Some(c) = rest.chars().next() {
        if c == '\\' && rest[1..].starts_with(|n: char| n.is_ascii_punctuation()) {
            out.push_str(&escaped(&rest[1..2]));
            before = '\\';
            rest = &rest[2..];
            continue;
        }
        if c == '`' {
            let marks = rest.bytes().take_while(|b| *b == b'`').count();
            if let Some(end) = rest[marks..].find(&rest[..marks]) {
                out.push_str(&format!("<code>{}</code>", escaped(rest[marks..marks + end].trim())));
                rest = &rest[marks * 2 + end..];
                before = '`';
                continue;
            }
        }
        let picture = rest.starts_with("![");
        if picture || c == '[' {
            let start = if picture { 2 } else { 1 };
            let link = rest.find("](").and_then(|mid| Some((mid, mid + 2 + rest[mid + 2..].find(')')?)));
            if let Some((mid, end)) = link.filter(|(mid, _)| *mid >= start) {
                let words = inline(&rest[start..mid]);
                let to = rest[mid + 2..end].split_whitespace().next().unwrap_or("");
                match picture {
                    true => out.push_str(&words),
                    false => out.push_str(&format!("<a href=\"{}\">{words}</a>", escaped(to).replace('"', "&quot;"))),
                }
                rest = &rest[end + 1..];
                before = ')';
                continue;
            }
        }
        let marked = [("**", "b"), ("__", "b"), ("~~", "s"), ("*", "i"), ("_", "i")].into_iter().find_map(|(mark, tag)| {
            let inner = rest.strip_prefix(mark)?;
            // snake_case is no emphasis.
            if inner.starts_with(char::is_whitespace) || mark.starts_with('_') && before.is_alphanumeric() {
                return None;
            }
            let end = inner.match_indices(mark).map(|m| m.0).find(|at| {
                let after = inner[at + mark.len()..].chars().next().unwrap_or(' ');
                *at > 0
                    && !inner[..*at].ends_with(char::is_whitespace)
                    && !(mark.len() == 1 && (after == mark.as_bytes()[0] as char || inner[..*at].ends_with(mark)))
                    && !(mark.starts_with('_') && after.is_alphanumeric())
            })?;
            Some((format!("<{tag}>{}</{tag}>", inline(&inner[..end])), mark.len() * 2 + end))
        });
        if let Some((html, length)) = marked {
            out.push_str(&html);
            rest = &rest[length..];
            before = '*';
            continue;
        }
        out.push_str(&escaped(&rest[..c.len_utf8()]));
        before = c;
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::to_html;

    #[test]
    fn blocks() {
        assert_eq!(to_html("# A *b*\ntext\nmore\n\nnew"), "<h1>A <i>b</i></h1><p>text more</p><p>new</p>");
        assert_eq!(to_html("- a\n- b\n  goes on\n  1. c\n- d\n\nend"), "<ul><li>a</li><li>b goes on</li><ol><li>c</li></ol><li>d</li></ul><p>end</p>");
        assert_eq!(to_html("```py\na < b\n\n```\n---\n> q\n> r"), "<pre>a &lt; b\n\n</pre><hr><blockquote><p>q r</p></blockquote>");
        assert_eq!(to_html("a  \nb"), "<p>a<br>b</p>");
        assert_eq!(to_html("| a | bb |\n|---|:-:|\n| ccc | d |"), "<pre>a    bb\n───  ──\nccc  d\n</pre>");
        assert_eq!(to_html("#no\n```\nopen"), "<p>#no</p><pre>open\n</pre>");
        assert_eq!(to_html(""), "");
    }

    #[test]
    fn words() {
        let one = |text: &str| to_html(text).replace("<p>", "").replace("</p>", "");
        assert_eq!(one("**a *b* c** ~~d~~ `x<y` ``a`b``"), "<b>a <i>b</i> c</b> <s>d</s> <code>x&lt;y</code> <code>a`b</code>");
        assert_eq!(one("[a](http://b/?c&d \"t\") ![pic](x.png)"), "<a href=\"http://b/?c&amp;d\">a</a> pic");
        assert_eq!(one("snake_case_name 2 * 3 * 4 \\*no\\* [x] ü_a_"), "snake_case_name 2 * 3 * 4 *no* [x] ü_a_");
        assert_eq!(one("_a_ __b__ ** `open"), "<i>a</i> <b>b</b> ** `open");
    }
}
