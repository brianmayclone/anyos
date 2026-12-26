//! Grows a selection step by step: word, text in quotes or brackets, with
//! them, whole lines, block, file. It works on the text alone, so it knows
//! every language and needs no language server.
use alloc::vec::Vec;

type Range = (usize, usize);

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 128
}

/// Pairs of quotes within a line. A quote after a letter is an apostrophe.
fn quoted(text: &[u8], line: Range) -> Vec<Range> {
    let mut found = Vec::new();
    let mut at = line.0;
    while at < line.1 {
        let quote = text[at];
        if matches!(quote, b'"' | b'`') || (quote == b'\'' && (at == line.0 || !word(text[at - 1]))) {
            let mut end = at + 1;
            while end < line.1 && text[end] != quote {
                end += if text[end] == b'\\' { 2 } else { 1 };
            }
            if end < line.1 {
                found.push((at, end + 1));
                at = end;
            }
        }
        at += 1;
    }
    found
}

/// Pairs of brackets around the range. Those in quotes do not count.
fn enclosing(text: &[u8], range: Range) -> Vec<Range> {
    let mut quotes = Vec::new();
    let mut start = 0;
    for line in text.split(|b| *b == b'\n') {
        quotes.extend(quoted(text, (start, start + line.len())));
        start += line.len() + 1;
    }
    let mut quotes = quotes.into_iter().peekable();
    let mut open: Vec<(u8, usize)> = Vec::new();
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        while quotes.next_if(|q| q.1 <= at).is_some() {}
        if let Some(q) = quotes.peek().filter(|q| q.0 == at && !(q.0 < range.0 && q.1 > range.1)) {
            at = q.1;
            continue;
        }
        match text[at] {
            b @ (b'(' | b'[' | b'{') => open.push((b, at)),
            b @ (b')' | b']' | b'}') => {
                let wanted = match b {
                    b')' => b'(',
                    b']' => b'[',
                    _ => b'{',
                };
                // One that was never closed is passed over.
                if let Some(i) = open.iter().rposition(|o| o.0 == wanted) {
                    let from = open[i].1;
                    open.truncate(i);
                    if from <= range.0 && at + 1 >= range.1 {
                        found.push((from, at + 1));
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }
    found
}

fn trimmed(text: &[u8], (mut from, mut to): Range) -> Range {
    while from < to && text[from].is_ascii_whitespace() {
        from += 1;
    }
    while to > from && text[to - 1].is_ascii_whitespace() {
        to -= 1;
    }
    (from, to)
}

/// The next larger piece of the text around the selection.
pub fn widen(text: &[u8], (from, to): Range) -> Range {
    let line_start = |at: usize| text[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let line_end = |at: usize| text[at..].iter().position(|b| *b == b'\n').map_or(text.len(), |i| at + i);
    let lines = (line_start(from), line_end(to));
    let mut pieces = alloc::vec![(0, text.len()), trimmed(text, lines)];

    let left = text[..from].iter().rposition(|b| !word(*b)).map_or(0, |i| i + 1);
    let right = text[to..].iter().position(|b| !word(*b)).map_or(text.len(), |i| to + i);
    if text[from..to].iter().all(|b| word(*b)) {
        pieces.push((left, right));
    }
    if line_end(from) >= to {
        for q in quoted(text, (lines.0, line_end(from))) {
            pieces.extend([(q.0 + 1, q.1 - 1), q]);
        }
    }
    for b in enclosing(text, (from, to)) {
        pieces.extend([trimmed(text, (b.0 + 1, b.1 - 1)), b]);
        // A block with the line it begins in.
        if text[b.0] == b'{' {
            let start = line_start(b.0);
            pieces.push((trimmed(text, (start, b.0)).0, b.1));
        }
    }
    pieces.retain(|p| p.0 <= from && p.1 >= to && p.1 - p.0 > to - from);
    pieces.into_iter().min_by_key(|p| p.1 - p.0).unwrap_or((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(text: &str, at: usize) -> Vec<&str> {
        let mut range = (at, at);
        let mut all = Vec::new();
        loop {
            let next = widen(text.as_bytes(), range);
            if next == range {
                return all;
            }
            range = next;
            all.push(&text[range.0..range.1]);
        }
    }

    #[test]
    fn from_word_to_file() {
        let text = "int f(int a) {\n    call(a + \"b) c\", 1);\n    x = 2;\n}\nint g;";
        let at = text.find("c\"").unwrap();
        assert_eq!(steps(text, at), [
            "c", "b) c", "\"b) c\"", "a + \"b) c\", 1", "(a + \"b) c\", 1)", "call(a + \"b) c\", 1);",
            "call(a + \"b) c\", 1);\n    x = 2;", "{\n    call(a + \"b) c\", 1);\n    x = 2;\n}",
            "int f(int a) {\n    call(a + \"b) c\", 1);\n    x = 2;\n}", text,
        ]);
    }

    #[test]
    fn broken_and_foreign_texts() {
        assert_eq!(steps("", 0), Vec::<&str>::new());
        assert_eq!(steps("äh (]) don't", 1 + 1), ["äh", "äh (]) don't"]);
        assert_eq!(steps("a(\"\\\"", 1).last(), Some(&"a(\"\\\""));
        for text in ["((((", "))))", "\"'`", "{\n\n}", "\\", "'\\"] {
            (0..=text.len()).for_each(|at| assert_eq!(steps(text, at).last(), Some(&text)));
        }
    }
}
