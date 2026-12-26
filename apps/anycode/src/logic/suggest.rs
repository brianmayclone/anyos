//! Chooses and orders suggestions for the word before the cursor. Some
//! servers leave this to the editor.
use super::lsp::Completion;
use alloc::vec::Vec;

/// Smaller is better, None does not match. Letters have to appear in order.
fn rank(word: &str, candidate: &str) -> Option<u32> {
    if candidate.starts_with(word) {
        return Some(if candidate.len() == word.len() { 0 } else { 1 });
    }
    let starts = candidate
        .as_bytes()
        .get(..word.len())
        .is_some_and(|c| c.eq_ignore_ascii_case(word.as_bytes()));
    if starts {
        return Some(2);
    }
    let mut rest = candidate.chars();
    let mut skipped = 0;
    for w in word.chars() {
        loop {
            let c = rest.next()?;
            if c.eq_ignore_ascii_case(&w) {
                break;
            }
            skipped += 1;
        }
    }
    Some(3 + skipped)
}

/// The best `limit` suggestions. Equal matches keep the order of the server,
/// and where it has none the shorter name comes first.
pub fn select<'a>(typed: impl Fn(&Completion) -> &'a str, list: Vec<Completion>, limit: usize) -> Vec<Completion> {
    let mut ranked: Vec<(u32, Completion)> = list
        .into_iter()
        .filter_map(|c| Some((rank(typed(&c), &c.filter)?, c)))
        .collect();
    ranked.sort_by(|(ra, a), (rb, b)| {
        (ra, &a.sort, a.filter.len()).cmp(&(rb, &b.sort, b.filter.len()))
    });
    ranked.truncate(limit);
    ranked.into_iter().map(|r| r.1).collect()
}

/// Symbol and tint for a CompletionItemKind of the protocol.
pub fn icon(kind: u32) -> (&'static str, u32) {
    match kind {
        2..=4 => ("cube", 0xFFB084DE),        // method, function, constructor
        5 | 10 => ("tag", 0xFF4FA3E3),        // field, property
        6 => ("variable", 0xFF4FA3E3),        // variable
        7 | 8 | 22 => ("box", 0xFFE0A458),    // class, interface, struct
        9 => ("package", 0xFFE0A458),         // module
        13 | 20 => ("list", 0xFFE0A458),      // enum
        12 | 21 => ("hash", 0xFF38AD84),      // value, constant
        14 => ("key", 0xFF8E8E93),            // keyword
        15 => ("template", 0xFF8E8E93),       // snippet
        17 => ("file", 0xFF8E8E93),
        19 => ("folder", 0xFF4FA3E3),
        25 => ("braces", 0xFFE0A458),         // type parameter
        _ => ("abc", 0xFF8E8E93),
    }
}

/// The same for the symbols of a project, which the protocol numbers in
/// another way.
pub fn symbol_icon(kind: u32) -> (&'static str, u32) {
    icon(match kind {
        2..=4 => 9,        // module, namespace, package
        5 | 11 | 23 => 7,  // class, interface, struct
        6 | 9 | 12 => 3,   // method, constructor, function
        7 | 8 => 5,        // property, field
        10 => 13,          // enum
        13 => 6,           // variable
        14 | 22 => 21,     // constant, enum member
        26 => 25,          // type parameter
        _ => 0,
    })
}

/// Start of the word that ends at `column`, in bytes.
pub fn word_start(line: &str, column: usize) -> usize {
    let head = line.get(..column).unwrap_or(line);
    head.char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || *c == '_')
        .last()
        .map_or(head.len(), |(i, _)| i)
}

/// Whether typing up to `column` should open suggestions.
pub fn triggers(line: &str, column: usize) -> bool {
    let Some(head) = line.get(..column) else {
        return false;
    };
    let start = word_start(line, column);
    if start < head.len() {
        return !head[start..].starts_with(|c: char| c.is_ascii_digit());
    }
    head.ends_with('.') || head.ends_with("->") || head.ends_with("::")
}

/// The same for HTML and CSS: after "<", within a tag and before a value.
pub fn page_triggers(line: &str, column: usize) -> bool {
    let Some(head) = line.get(..column) else {
        return false;
    };
    let tag = head.rfind('<').filter(|at| !head[*at..].contains('>'));
    match head.chars().last() {
        Some('<' | '-' | '$' | '@') => true,
        Some('/') => tag.is_some(),
        Some(' ' | '"' | '\'') if tag.is_some() => true,
        Some(' ') => tag.is_none() && head.trim_end().ends_with(':'),
        Some(':') => tag.is_none(),
        _ => false,
    }
}

/// Whether the end of a line is inside a comment that starts with `mark`.
pub fn in_comment(head: &str, mark: &str) -> bool {
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in head.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if c == '\\' => escaped = true,
            Some(q) if q == c => quote = None,
            Some(_) => {}
            None if head[at..].starts_with(mark) => return true,
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn item(name: &str) -> Completion {
        Completion {
            label: name.into(),
            kind: 0,
            detail: String::new(),
            filter: name.into(),
            sort: String::new(),
            insert: name.into(),
            range: None,
            snippet: false,
            extra: Vec::new(),
        }
    }

    #[test]
    fn shorter_names_come_first() {
        let list = ["set_text_align", "set_text"].map(item);
        assert_eq!(select(|_| "set_te", list.to_vec(), 5)[0].label, "set_text");
    }

    #[test]
    fn best_match_comes_first() {
        let list = ["my_len", "Length", "len", "lens", "size", "le_n"].map(item);
        let names: Vec<_> = select(|_| "len", list.to_vec(), 5)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(names, ["len", "lens", "Length", "le_n", "my_len"]);
        assert_eq!(select(|_| "", [item("b"), item("a")].to_vec(), 9)[0].label, "b");
    }

    #[test]
    fn comments() {
        for (head, mark, inside) in [
            ("x = 1  # a", "#", true),
            ("x = '# a", "#", false),
            ("x = 'it\\'s # a' # b", "#", true),
            ("let u = \"http://a", "//", false),
            ("a / b", "//", false),
        ] {
            assert_eq!(in_comment(head, mark), inside, "{head}");
        }
    }

    #[test]
    fn page_triggers_open_in_tags_and_before_values() {
        for (line, opens) in [
            ("<", true), ("</", true), ("<a ", true), ("<a href=\"", true), ("<p>one ", false), ("<p>\"", false),
            ("  color:", true), ("  color: ", true), ("  color: red ", false), ("a / ", false), ("", false), ("--", true),
        ] {
            assert_eq!(page_triggers(line, line.len()), opens, "{line}");
        }
    }

    #[test]
    fn words_and_triggers() {
        assert_eq!(word_start("a.größe", 9), 2);
        assert_eq!(word_start("x + ", 4), 4);
        assert_eq!(word_start("ä", 1), 0); // inside a character
        for (line, opens) in [
            ("foo", true), ("p->", true), ("a::", true), ("v.", true),
            ("x ", false), ("12", false), ("", false), ("a >", false),
        ] {
            assert_eq!(triggers(line, line.len()), opens, "{line}");
        }
    }
}
