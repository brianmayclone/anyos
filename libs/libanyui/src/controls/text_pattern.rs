//! Regular expressions for finding text, in the notation of JavaScript.
use alloc::{string::String, vec::Vec};
use libregex::regexp::{Match, Regex};

pub(crate) struct Pattern(Regex);

impl Pattern {
    /// None if the pattern is not valid.
    pub fn new(text: &str, case: bool) -> Option<Self> {
        let regex = complete(text).then(|| Regex::new(text, if case { "" } else { "i" }).ok());
        regex.flatten().map(Self)
    }

    /// The matches of a line. Empty ones are left out, as nobody could see them.
    pub fn all(&self, line: &str) -> Vec<(usize, usize)> {
        self.matches(line).into_iter().map(|(_, at)| at).collect()
    }

    /// The matches with what takes their place: `$1` stands for a group,
    /// `$&` for the match, `$$` for the sign itself, `\n` and `\t` for a new
    /// line and a tab.
    pub fn edits(&self, line: &str, new: &str) -> Vec<(usize, usize, String)> {
        let bytes = Bytes::of(line);
        let edit = |(m, (start, end)): (Match, (usize, usize))| {
            let groups: Vec<_> = m.groups.iter().map(|g| g.map_or("", |g| {
                let (start, end) = bytes.range(g.0, g.1);
                &line[start..end]
            })).collect();
            (start, end, expand(new, &groups))
        };
        self.matches(line).into_iter().map(edit).collect()
    }

    fn matches(&self, line: &str) -> Vec<(Match, (usize, usize))> {
        let bytes = Bytes::of(line);
        let mut done = 0;
        let found = self.0.exec_all(line).into_iter().map(|m| (bytes.range(m.start, m.end), m));
        // The second half of a character can match again.
        found
            .filter(|((start, end), _)| end > start && *start >= done && { done = *end; true })
            .map(|(at, m)| (m, at))
            .collect()
    }
}

/// Whether nothing is left open or without a meaning, as while it is typed.
/// The engine is more patient.
fn complete(text: &str) -> bool {
    let (mut open, mut class, mut start) = (0, false, true);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let first = core::mem::take(&mut start);
        match c {
            '\\' if chars.next().is_none() => return false,
            ']' if class => class = false,
            _ if class => {}
            '[' => class = true,
            '(' => {
                open += 1;
                start = chars.next_if_eq(&'?').is_none();
            }
            ')' if open == 0 => return false,
            ')' => open -= 1,
            '|' => start = true,
            '*' | '+' | '?' if first => return false,
            _ => {}
        }
    }
    open == 0 && !class
}

/// Byte offsets of UTF-16 code units. None for ASCII, where they are equal.
struct Bytes(Option<Vec<usize>>, usize);

impl Bytes {
    fn of(line: &str) -> Self {
        let units = || line.char_indices().flat_map(|(at, c)| core::iter::repeat_n(at, c.len_utf16())).collect();
        Self((!line.is_ascii()).then(units), line.len())
    }

    /// Half of a character counts as the whole.
    fn range(&self, start: usize, end: usize) -> (usize, usize) {
        let Some(units) = &self.0 else { return (start, end) };
        let at = |unit: usize| units.get(unit).copied().unwrap_or(self.1);
        let half = end > start && end < units.len() && units[end] == units[end - 1];
        (at(start), at(end + half as usize))
    }
}

fn expand(new: &str, groups: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = new;
    while let Some(at) = rest.find(['$', '\\']) {
        out.push_str(&rest[..at]);
        let sign = &rest[at..at + 1];
        let next = &rest[at + 1..];
        let digits = next.bytes().take(2).take_while(u8::is_ascii_digit).count();
        // `$12` means the first group and a 2 if there is no twelfth.
        let group = (1..=digits).rev().find_map(|n| {
            let index = next[..n].parse::<usize>().ok().filter(|i| (1..groups.len()).contains(i))?;
            Some((groups[index], n))
        });
        let (text, used) = match (sign, next.bytes().next()) {
            ("$", Some(b'$')) => ("$", 1),
            ("$", Some(b'&')) => (groups[0], 1),
            ("$", _) => group.unwrap_or(("$", 0)),
            (_, Some(b'n')) => ("\n", 1),
            (_, Some(b't')) => ("\t", 1),
            (_, Some(b'\\')) => ("\\", 1),
            _ => ("\\", 0),
        };
        out.push_str(text);
        rest = &next[used..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(pattern: &str, line: &str) -> Vec<(usize, usize)> {
        Pattern::new(pattern, true).unwrap().all(line)
    }

    fn replaced(pattern: &str, line: &str, new: &str) -> Vec<String> {
        Pattern::new(pattern, true).unwrap().edits(line, new).into_iter().map(|e| e.2).collect()
    }

    #[test]
    fn matches_in_bytes() {
        assert_eq!(all(r"\d+", "a1 b22 c"), [(1, 2), (4, 6)]);
        assert_eq!(all(r"^\s+", "  a  b"), [(0, 2)]);
        assert_eq!(all("x*", "axxb"), [(1, 3)]);
        assert_eq!(all(r"\w+$", "über ok"), [(6, 8)]);
        assert_eq!(all("ü.", "aüb"), [(1, 4)]);
        // Never half a character.
        assert_eq!(all(".", "😀a"), [(0, 4), (4, 5)]);
        assert_eq!(all("b", "😀b"), [(4, 5)]);
        for wrong in ["(", ")", "a(b", "[a", "a\\", "*", "a|*", "(+)", "(?:a"] {
            assert!(Pattern::new(wrong, true).is_none(), "{wrong}");
        }
        for right in [r"\(", "[(]", "()", "(?:a)?", "(?<n>a)+", "a|", r"[\]]", "a{2}", "[^)]*"] {
            assert!(Pattern::new(right, true).is_some(), "{right}");
        }
        assert_eq!(Pattern::new("ab", false).unwrap().all("AB"), [(0, 2)]);
    }

    #[test]
    fn gives_up_on_endless_work() {
        // Trying every way to split the letters would take years.
        assert_eq!(all("(a+)+b", &"a".repeat(5000)), []);
        assert_eq!(all(r"(\w+\s*)+;", &"some words ".repeat(500)), []);
        assert_eq!(all("(ab|c)*d", &("ab".repeat(5000) + "d")), [(0, 10001)]);
    }

    #[test]
    fn groups_in_the_new_text() {
        assert_eq!(replaced(r"(\w+)\((\w*)\)", "f(a)", "$2.$1()"), ["a.f()"]);
        assert_eq!(replaced("a", "a", r"$$1 $& $1 \t\\n\x $"), ["$1 a $1 \t\\n\\x $"]);
        assert_eq!(replaced("(ü)|b", "üb", "[$1]"), ["[ü]", "[]"]);
        assert_eq!(replaced("(a)", "a", "$12"), ["a2"]);
    }
}
