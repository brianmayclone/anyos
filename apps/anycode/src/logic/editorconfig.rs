//! `.editorconfig`, the rules of a project for indenting and saving. The format
//! is described at editorconfig.org.
use alloc::{string::String, vec::Vec};

use crate::util::path;

pub const NAME: &str = ".editorconfig";
/// More alternatives than this in one pattern are not worth the time.
const MOST_PATTERNS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ending {
    Lf,
    CrLf,
}

/// What the project says about one file. None is up to the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub tabs: Option<bool>,
    pub indent: Option<u32>,
    pub tab_width: Option<u32>,
    pub ending: Option<Ending>,
    pub trim: Option<bool>,
    pub final_line: Option<bool>,
}

/// Collects the rules from the folder of the file up to the one that says it
/// is the first.
pub fn of_file(file: &str) -> Rules {
    collect(file, |name| anyos_std::fs::read_to_string(name).ok())
}

fn collect(file: &str, read: impl Fn(&str) -> Option<String>) -> Rules {
    let mut texts = Vec::new();
    let mut folder = path::parent(file);
    loop {
        if let Some(text) = read(&path::join(folder, NAME)) {
            let first = text.lines().map(str::trim).take_while(|l| !l.starts_with('['));
            let first = first.filter_map(pair).any(|(k, v)| k == "root" && v == "true");
            texts.push((folder, text));
            if first {
                break;
            }
        }
        let next = path::parent(folder);
        if next.len() >= folder.len() {
            break;
        }
        folder = next;
    }
    let mut rules = Rules::default();
    // The closest file has the last word. `indent_size = tab` needs the width.
    let mut by_tab = false;
    for (folder, text) in texts.iter().rev() {
        let below = file[folder.len()..].trim_start_matches('/');
        let mut applies = false;
        for line in text.lines().map(str::trim) {
            if let Some(pattern) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                applies = matches(pattern, below);
            } else if let Some((key, value)) = pair(line).filter(|_| applies) {
                rules.set(&key, &value, &mut by_tab);
            }
        }
    }
    if by_tab {
        rules.indent = rules.tab_width;
    }
    rules
}

/// How a text is indented: the blanks of one step, and whether by tabs.
pub fn found_in(text: &str) -> (Option<u32>, bool) {
    let begins = |c| text.lines().filter(|l| l.starts_with(c)).count();
    if begins('\t') > begins(' ') {
        return (None, true);
    }
    // One blank is that of a comment over several lines.
    let blanks = text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start_matches(' ').len());
    (blanks.filter(|n| (2..=8).contains(n)).min().map(|n| n as u32), false)
}

fn pair(line: &str) -> Option<(String, String)> {
    if line.starts_with(['#', ';']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim().to_ascii_lowercase(), value.trim().to_ascii_lowercase()))
}

impl Rules {
    fn set(&mut self, key: &str, value: &str, by_tab: &mut bool) {
        let flag = match value {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        let count = value.parse().ok().filter(|n| (1..=16).contains(n));
        match key {
            "indent_style" => self.tabs = match value {
                "tab" => Some(true),
                "space" => Some(false),
                _ => None,
            },
            "indent_size" => {
                *by_tab = value == "tab";
                self.indent = count;
            }
            "tab_width" => self.tab_width = count,
            "end_of_line" => self.ending = match value {
                "lf" => Some(Ending::Lf),
                "crlf" => Some(Ending::CrLf),
                _ => None,
            },
            "trim_trailing_whitespace" => self.trim = flag,
            "insert_final_newline" => self.final_line = flag,
            _ => {}
        }
    }

    /// The columns of one step, and of a tab character.
    pub fn width(&self, usual: u32) -> u32 {
        match self.tabs {
            Some(true) => self.tab_width.or(self.indent),
            _ => self.indent.or(self.tab_width),
        }
        .unwrap_or(usual)
    }

    /// The text without what the rules forbid. It has plain line feeds.
    pub fn tidied(&self, text: &[u8]) -> Vec<u8> {
        let mut text = if self.trim == Some(true) { trimmed(text) } else { text.to_vec() };
        match self.final_line {
            Some(true) if text.last().is_some_and(|b| *b != b'\n') => text.push(b'\n'),
            Some(false) => {
                while text.last() == Some(&b'\n') {
                    text.pop();
                }
            }
            _ => {}
        }
        text
    }

    /// The text with the line ends that it has on the disk.
    pub fn ended(&self, text: Vec<u8>, usual: Ending) -> Vec<u8> {
        if self.ending.unwrap_or(usual) == Ending::Lf {
            return text;
        }
        let mut out = Vec::with_capacity(text.len() + text.len() / 16);
        for b in text {
            if b == b'\n' {
                out.push(b'\r');
            }
            out.push(b);
        }
        out
    }
}

fn trimmed(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for (i, line) in text.split(|b| *b == b'\n').enumerate() {
        if i > 0 {
            out.push(b'\n');
        }
        let end = line.iter().rposition(|b| !matches!(b, b' ' | b'\t')).map_or(0, |at| at + 1);
        out.extend_from_slice(&line[..end]);
    }
    out
}

/// How the lines of a file end. The first one decides.
pub fn ending(text: &[u8]) -> Ending {
    match text.iter().position(|b| *b == b'\n') {
        Some(at) if at > 0 && text[at - 1] == b'\r' => Ending::CrLf,
        _ => Ending::Lf,
    }
}

// ── Patterns ───────────────────────────────────────────────────

/// `below` is the path under the folder of the rules.
fn matches(pattern: &str, below: &str) -> bool {
    let mut all = Vec::new();
    alternatives(pattern, &mut all);
    all.iter().any(|p| match p.strip_prefix('/') {
        Some(p) => glob(p.as_bytes(), below.as_bytes()),
        None if p.contains('/') => glob(p.as_bytes(), below.as_bytes()),
        // Without a folder it is about the name alone.
        None => glob(p.as_bytes(), path::basename(below).as_bytes()),
    })
}

/// Writes out `{a,b}`. A single word in braces stands for itself.
fn alternatives(pattern: &str, out: &mut Vec<String>) {
    if out.len() >= MOST_PATTERNS {
        return;
    }
    let mut from = 0;
    while let Some(open) = pattern[from..].find('{').map(|at| from + at) {
        let mut depth = 0;
        let mut commas = Vec::new();
        let close = pattern[open..].char_indices().find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                ',' if depth == 1 => commas.push(open + i),
                _ => {}
            }
            (depth == 0).then_some(open + i)
        });
        let Some(close) = close else { break };
        let (before, inside, after) = (&pattern[..open], &pattern[open + 1..close], &pattern[close + 1..]);
        if !commas.is_empty() {
            let mut start = open + 1;
            for end in commas.into_iter().chain([close]) {
                alternatives(&alloc::format!("{before}{}{after}", &pattern[start..end]), out);
                start = end + 1;
            }
            return;
        }
        if let Some((low, high)) = range(inside) {
            for n in (low..=high).take(MOST_PATTERNS) {
                alternatives(&alloc::format!("{before}{n}{after}"), out);
            }
            return;
        }
        from = close + 1;
    }
    out.push(String::from(pattern));
}

fn range(text: &str) -> Option<(i32, i32)> {
    let (a, b) = text.split_once("..")?;
    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
    Some(if a <= b { (a, b) } else { (b, a) })
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let Some(&first) = pattern.first() else { return text.is_empty() };
    match first {
        b'*' if pattern.get(1) == Some(&b'*') => {
            let rest = &pattern[2..];
            // "a/**/b" is also "a/b".
            (rest.first() == Some(&b'/') && glob(&rest[1..], text)) || (0..=text.len()).any(|n| glob(rest, &text[n..]))
        }
        b'*' => {
            let most = text.iter().position(|b| *b == b'/').unwrap_or(text.len());
            (0..=most).any(|n| glob(&pattern[1..], &text[n..]))
        }
        b'?' => {
            let Some(length) = sign(text).filter(|_| text[0] != b'/') else { return false };
            glob(&pattern[1..], &text[length..])
        }
        b'[' => match pattern.iter().position(|b| *b == b']').filter(|end| *end > 1) {
            Some(end) => {
                let Some(&b) = text.first().filter(|b| **b != b'/') else { return false };
                let (not, set) = match &pattern[1..end] {
                    [b'!', set @ ..] => (true, set),
                    set => (false, set),
                };
                member(set, b) != not && glob(&pattern[end + 1..], &text[1..])
            }
            None => text.first() == Some(&b'[') && glob(&pattern[1..], &text[1..]),
        },
        b'\\' if pattern.len() > 1 => text.first() == Some(&pattern[1]) && glob(&pattern[2..], &text[1..]),
        b => text.first() == Some(&b) && glob(&pattern[1..], &text[1..]),
    }
}

fn member(set: &[u8], b: u8) -> bool {
    let mut i = 0;
    while i < set.len() {
        if i + 2 < set.len() && set[i + 1] == b'-' {
            if (set[i]..=set[i + 2]).contains(&b) {
                return true;
            }
            i += 3;
        } else {
            if set[i] == b {
                return true;
            }
            i += 1;
        }
    }
    false
}

/// Bytes of the first character.
fn sign(text: &[u8]) -> Option<usize> {
    let first = *text.first()?;
    let length = match first {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    };
    Some(length.min(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_follow_the_standard() {
        for (pattern, file, good) in [
            ("*", "src/a.rs", true),
            ("*.rs", "src/a.rs", true),
            ("*.rs", "a.rsx", false),
            ("*.{js,ts}", "web/x.ts", true),
            ("*.{js,ts}", "web/x.css", false),
            ("{package,tsconfig}.json", "package.json", true),
            ("{single}.b", "{single}.b", true),
            ("lib/**.js", "lib/deep/x.js", true),
            ("lib/*.js", "lib/deep/x.js", false),
            ("a/**/b.c", "a/b.c", true),
            ("/Makefile", "Makefile", true),
            ("/Makefile", "sub/Makefile", false),
            ("Makefile", "sub/Makefile", true),
            ("file[0-9].txt", "file7.txt", true),
            ("file[!0-9].txt", "file7.txt", false),
            ("v{1..12}.md", "v10.md", true),
            ("v{1..12}.md", "v13.md", false),
            ("?.md", "ä.md", true),
        ] {
            assert_eq!(matches(pattern, file), good, "{pattern} {file}");
        }
    }

    #[test]
    fn the_closest_file_has_the_last_word() {
        let read = |name: &str| {
            Some(String::from(match name {
                "/.editorconfig" => "[*]\ntrim_trailing_whitespace = true",
                "/p/.editorconfig" => "; rules\nroot = true\n[*]\nindent_style = space\nindent_size = 2\nend_of_line = CRLF\n[Makefile]\nindent_style = tab\nindent_size = tab\ntab_width = 8",
                "/p/web/.editorconfig" => "[*.js]\nindent_size = 3\ninsert_final_newline = true\nend_of_line = unset",
                _ => return None,
            }))
        };
        let js = collect("/p/web/x.js", read);
        assert_eq!(js, Rules { tabs: Some(false), indent: Some(3), final_line: Some(true), ..Default::default() });
        let make = collect("/p/Makefile", read);
        assert_eq!((make.tabs, make.width(4), make.trim), (Some(true), 8, None));
        assert_eq!(make.ending, Some(Ending::CrLf));
        assert_eq!(collect("/other/x.js", read).trim, Some(true));
    }

    #[test]
    fn saving_applies_the_rules() {
        let rules = Rules { trim: Some(true), final_line: Some(true), ..Default::default() };
        assert_eq!(rules.tidied(b"a \t\n  \nb "), b"a\n\nb\n");
        assert_eq!(rules.tidied(b""), b"");
        assert_eq!(Rules::default().ended(b"a \nb".to_vec(), Ending::CrLf), b"a \r\nb");
        let none = Rules { final_line: Some(false), ending: Some(Ending::Lf), ..Default::default() };
        assert_eq!(none.tidied(b"a\n\n"), b"a");
        assert_eq!(none.ended(b"a\nb".to_vec(), Ending::CrLf), b"a\nb");
        assert_eq!(ending(b"a\r\nb\n"), Ending::CrLf);
        assert_eq!(ending(b"\nb\r\n"), Ending::Lf);
    }

    #[test]
    fn sees_how_a_text_is_indented() {
        assert_eq!(found_in("a\n    b\n        c\n"), (Some(4), false));
        assert_eq!(found_in("/*\n * a\n */\n  b\n"), (Some(2), false));
        assert_eq!(found_in("a\n\tb\n"), (None, true));
        assert_eq!(found_in("a\n"), (None, false));
    }
}
