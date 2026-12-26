//! Blocks of code behind a short word, with places to fill in. The text has the
//! usual form: `$1`, `${1:name}`, `${1|one,two|}`, `$0` for the end, and
//! variables such as `$TM_FILENAME`.
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use anyos_std::json::Value;

use super::lsp::Completion;

/// One of the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snippet {
    /// The word to type.
    pub word: String,
    pub about: String,
    /// Name of a language, empty for all.
    pub language: String,
    pub body: String,
}

const FIELDS: [&str; 4] = ["word", "about", "language", "body"];

pub fn read(list: &Value) -> Vec<Snippet> {
    let one = |item: &Value| {
        let [word, about, language, body] = FIELDS.map(|f| String::from(item[f].as_str().unwrap_or("")));
        Snippet { word, about, language, body }
    };
    list.as_array().map_or_else(Vec::new, |all| all.iter().map(one).collect())
}

pub fn write(all: &[Snippet]) -> Value {
    let mut list = Value::new_array();
    for s in all {
        let mut item = Value::new_object();
        for (name, value) in FIELDS.iter().zip([&s.word, &s.about, &s.language, &s.body]) {
            item.set(name, value.as_str().into());
        }
        list.push(item);
    }
    list
}

/// Text ready to insert, and the ranges that Tab leads to, one after the other.
#[derive(Debug, Default, PartialEq)]
pub struct Filled {
    pub text: String,
    pub stops: Vec<Vec<(usize, usize)>>,
}

struct Reader<'a> {
    body: &'a str,
    at: usize,
    out: String,
    /// What stands at a place, for the others with the same number.
    values: BTreeMap<u32, String>,
    stops: BTreeMap<u32, Vec<(usize, usize)>>,
    /// Before each new line.
    indent: &'a str,
    /// In place of a tab.
    tab: &'a str,
    known: &'a dyn Fn(&str) -> Option<String>,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.body[self.at..].chars().next()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn take(&mut self, wanted: impl Fn(char) -> bool) -> String {
        let rest = &self.body[self.at..];
        let end = rest.find(|c| !wanted(c)).unwrap_or(rest.len());
        self.at += end;
        String::from(&rest[..end])
    }

    /// Reads up to the end, or up to the brace that closes a place.
    fn read(&mut self, inner: bool) {
        while let Some(c) = self.next() {
            match c {
                '\\' => match self.body[self.at..].chars().next() {
                    Some(sign @ ('\\' | '$' | '}')) => {
                        self.at += 1;
                        self.out.push(sign);
                    }
                    _ => self.out.push(c),
                },
                '}' if inner => return,
                '$' => self.place(),
                '\n' => {
                    self.out.push('\n');
                    self.out.push_str(self.indent);
                }
                '\t' => self.out.push_str(self.tab),
                '\r' => {}
                _ => self.out.push(c),
            }
        }
    }

    fn place(&mut self) {
        let start = self.at;
        let braces = self.body[self.at..].starts_with('{');
        self.at += braces as usize;
        let number = self.take(|c| c.is_ascii_digit());
        let name = if number.is_empty() { self.take(|c| c.is_ascii_alphanumeric() || c == '_') } else { String::new() };
        let kind = if braces { self.next() } else { None };
        if number.is_empty() && name.is_empty() || braces && !matches!(kind, Some('}' | ':' | '|' | '/')) {
            // Only a dollar sign.
            self.at = start;
            self.out.push('$');
            return;
        }
        let from = self.out.len();
        if let Ok(number) = number.parse::<u32>() {
            match kind {
                Some(':') => self.read(true),
                Some('|') => self.choice(),
                Some('/') => self.skip(),
                _ => {}
            }
            // A place without a text shows that of the others.
            if self.out.len() == from {
                if let Some(value) = self.values.get(&number) {
                    self.out.push_str(value);
                }
            } else {
                self.values.entry(number).or_insert_with(|| String::from(&self.out[from..]));
            }
            self.stops.entry(number).or_default().push((from, self.out.len()));
            return;
        }
        let value = (self.known)(&name);
        match kind {
            Some(':') => {
                let stops = self.stops.clone();
                self.read(true);
                if value.is_some() {
                    self.out.truncate(from);
                    self.stops = stops;
                }
            }
            Some('/') => self.skip(),
            _ => {}
        }
        self.out.push_str(&value.unwrap_or_default());
    }

    /// The first of several texts.
    fn choice(&mut self) {
        let mut first = true;
        while let Some(c) = self.next() {
            match c {
                '\\' => {
                    let sign = self.next();
                    if let Some(sign) = sign.filter(|_| first) {
                        self.out.push(sign);
                    }
                }
                ',' => first = false,
                '|' => {
                    self.take(|c| c == '}');
                    return;
                }
                _ if first => self.out.push(c),
                _ => {}
            }
        }
    }

    /// Changes to a text are left out.
    fn skip(&mut self) {
        let mut depth = 1;
        while let Some(c) = self.next() {
            match c {
                '\\' => {
                    self.next();
                }
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return;
            }
        }
    }
}

/// `indent` stands before the line it is inserted in, `tab` for one step
/// further. `known` tells the value of a variable.
pub fn fill(body: &str, indent: &str, tab: &str, known: &dyn Fn(&str) -> Option<String>) -> Filled {
    let mut values = BTreeMap::new();
    let mut result = Filled::default();
    // Places can repeat a text that only follows later.
    for _ in 0..2 {
        let mut reader = Reader { body, at: 0, out: String::new(), values, stops: BTreeMap::new(), indent, tab, known };
        reader.read(false);
        let mut stops = reader.stops;
        let end = stops.remove(&0).unwrap_or_else(|| alloc::vec![(reader.out.len(), reader.out.len())]);
        result = Filled { stops: stops.into_values().chain([end]).collect(), text: reader.out };
        values = reader.values;
    }
    result
}

/// Text that means nothing but itself.
pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    let mut signs = text.chars().peekable();
    while let Some(c) = signs.next() {
        if c == '$' || c == '\\' && matches!(signs.peek(), Some('\\' | '$' | '}')) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The body for a new one: without the space that all lines begin with.
pub fn from_selection(text: &str) -> String {
    let text = text.trim_end();
    let space = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    // The selection often begins behind the space of its first line.
    let behind = text.lines().next().is_some_and(|l| space(l) == 0);
    let least = text.lines().skip(behind as usize).filter(|l| !l.trim().is_empty()).map(space).min().unwrap_or(0);
    let lines: Vec<&str> =
        text.lines().enumerate().map(|(i, l)| if i == 0 { l.trim_start() } else { l.get(least..).unwrap_or("") }).collect();
    escaped(&lines.join("\n"))
}

/// How the code begins, for the line below the list.
fn first_line(body: &str) -> String {
    let text = fill(body, "", " ", &|_| None).text;
    String::from(text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(""))
}

/// Adds the suggestions of the user and of Studio for a language to those that
/// are known already.
pub fn offer(own: &[Snippet], usual: &[(&str, &str)], language: &str, known: &mut Vec<Completion>) {
    let one = |word: &str, about: &str, body: &str, first: bool| Completion {
        label: word.into(),
        kind: 15,
        detail: about.into(),
        filter: word.into(),
        // Before all others that fit as well.
        sort: if first { String::new() } else { "~".into() },
        insert: body.into(),
        snippet: true,
        range: None,
        extra: Vec::new(),
    };
    let fits = |s: &&Snippet| !s.word.is_empty() && !s.body.is_empty() && (s.language.is_empty() || s.language == language);
    let mut all: Vec<Completion> = own.iter().filter(fits).map(|s| {
        one(&s.word, &if s.about.is_empty() { first_line(&s.body) } else { s.about.clone() }, &s.body, true)
    }).collect();
    // The blocks of the servers are not indented, ours are.
    known.retain(|c| c.kind != 15 || !usual.iter().any(|u| u.0 == c.filter));
    for (word, body) in usual {
        if !all.iter().any(|c| c.filter == *word) && !known.iter().any(|c| c.snippet && c.filter == *word) {
            all.push(one(word, &first_line(body), body, false));
        }
    }
    known.append(&mut all);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(body: &str) -> (String, Vec<Vec<(usize, usize)>>) {
        let known = |name: &str| (name == "TM_FILENAME").then(|| String::from("a.rs"));
        let f = fill(body, "  ", "    ", &known);
        (f.text, f.stops)
    }

    #[test]
    fn places_and_their_texts() {
        assert_eq!(plain("fn ${1:name}($2) {\n\t$0\n}"), ("fn name() {\n      \n  }".into(), vec![vec![(3, 7)], vec![(8, 8)], vec![(18, 18)]]));
        // The same place twice, once before its text is known.
        assert_eq!(plain("$1 = ${1:x};"), ("x = x;".into(), vec![vec![(0, 1), (4, 5)], vec![(6, 6)]]));
        assert_eq!(plain("${1:a ${2:b}}"), ("a b".into(), vec![vec![(0, 3)], vec![(2, 3)], vec![(3, 3)]]));
        assert_eq!(plain("${1|one,two\\,|}!"), ("one!".into(), vec![vec![(0, 3)], vec![(4, 4)]]));
        assert_eq!(plain("${1/(.*)/${1:/upcase}/}x"), ("x".into(), vec![vec![(0, 0)], vec![(1, 1)]]));
    }

    #[test]
    fn variables_and_plain_signs() {
        assert_eq!(plain("$TM_FILENAME ${TM_FILENAME:x} ${OTHER:y}$OTHER").0, "a.rs a.rs y");
        for (body, text) in [("$ 5 ${ \\$1 \\} \\n", "$ 5 ${ $1 } \\n"), ("a}b", "a}b"), ("\u{e4}$", "\u{e4}$"), ("${1:open", "open")] {
            assert_eq!(plain(body).0, text, "{body}");
        }
    }

    #[test]
    fn a_selection_becomes_a_body() {
        let text = "if (a) {\n        b(\"$x\");\n\n    }\n";
        let body = from_selection(text);
        assert_eq!(body, "if (a) {\n    b(\"\\$x\");\n\n}");
        for text in ["\\n \\\\ \\} \\$ {}", "a\\"] {
            assert_eq!(fill(&escaped(text), "", "", &|_| None).text, text);
        }
        assert_eq!(from_selection("    a {\n        b\n"), "a {\n    b");
        assert_eq!(fill(&body, "", "\t", &|_| None).text, "if (a) {\n    b(\"$x\");\n\n}");
    }

    #[test]
    fn suggestions_do_not_repeat() {
        let own = [("for", "C", "\n${1:x}"), ("log", "", "y\nz"), ("fn", "Rust", "f"), ("new", "", ""), ("", "", "n")]
            .map(|(word, language, body)| Snippet { word: word.into(), language: language.into(), body: body.into(), ..Snippet::default() });
        let mut all = Vec::new();
        offer(&[], &[("main", "server"), ("while", "server"), ("if", "server"), ("do", "server")], "C", &mut all);
        all[0].kind = 3;
        (all[2].kind, all[2].snippet) = (14, false);
        offer(&own, &[("for", ""), ("main", ""), ("while", ""), ("if", "")], "C", &mut all);
        let words: Vec<_> = all.iter().map(|c| (c.label.as_str(), c.detail.as_str())).collect();
        assert_eq!(words, [("main", "server"), ("if", "server"), ("do", "server"), ("for", "x"), ("log", "y"), ("while", ""), ("if", "")]);
        assert_eq!(read(&write(&own)), own);
        assert!(read(&Value::Null).is_empty());
    }
}
