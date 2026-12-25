//! Finds text in the files of a project, a few files at a time.
use super::text_find::Query;
use crate::util::path;
use alloc::string::String;
use alloc::vec::Vec;

/// So many lines are shown at most.
pub const LIMIT: usize = 1000;
/// Folders with files that tools have made.
const SKIPPED: [&str; 7] = [".git", "target", "build", "node_modules", ".cache", ".venv", "__pycache__"];

/// A line with at least one match.
pub struct SearchResult {
    pub file_path: String,
    /// From 1 on.
    pub line_number: u32,
    /// Byte of the first match in the line.
    pub column: u32,
    pub line_text: String,
}

pub struct Search {
    query: Query,
    folders: Vec<String>,
    files: Vec<String>,
    pub results: Vec<SearchResult>,
    /// Matches in the shown lines.
    pub matches: usize,
    /// There was more than `LIMIT`.
    pub full: bool,
}

impl Search {
    pub fn new(root: &str, text: &str, flags: u32) -> Option<Self> {
        Some(Self {
            query: Query::new(text.as_bytes(), flags)?,
            folders: Vec::from([String::from(root)]),
            files: Vec::new(),
            results: Vec::new(),
            matches: 0,
            full: false,
        })
    }

    /// Looks into the next folder or file. False when there is none left.
    /// `list` gives folders (true) and files of a folder, `read` the text of a file.
    pub fn step(&mut self, list: impl Fn(&str) -> Vec<(String, bool)>, read: impl Fn(&str) -> Option<String>) -> bool {
        if self.full {
            return false;
        }
        if let Some(file) = self.files.pop() {
            if let Some(text) = read(&file) {
                self.look_into(&file, &text);
            }
            return true;
        }
        let Some(folder) = self.folders.pop() else { return false };
        let mut entries = list(&folder);
        // The last one comes first.
        entries.sort_by(|a, b| b.cmp(a));
        for (name, is_folder) in entries {
            let place = path::join(&folder, &name);
            if !is_folder {
                self.files.push(place);
            } else if !SKIPPED.contains(&name.as_str()) {
                self.folders.push(place);
            }
        }
        true
    }

    fn look_into(&mut self, file: &str, text: &str) {
        for (number, line) in lines(text) {
            let mut found = self.query.all(line.as_bytes());
            let Some((column, _)) = found.next() else { continue };
            if self.results.len() == LIMIT {
                self.full = true;
                return;
            }
            self.matches += 1 + found.count();
            self.results.push(SearchResult {
                file_path: String::from(file),
                line_number: number as u32 + 1,
                column: column as u32,
                line_text: excerpt(line, column),
            });
        }
    }

    /// Line, start and end of all matches in a text, and what takes their place.
    pub fn edits(&self, text: &str, new: &str) -> Vec<(u32, u32, u32, String)> {
        let edits = lines(text).flat_map(|(n, line)| {
            let edits = self.query.edits(line.as_bytes(), new.as_bytes()).into_iter();
            edits.map(move |e| (n as u32, e.0 as u32, e.1 as u32, String::from_utf8_lossy(&e.2).into_owned()))
        });
        edits.collect()
    }

    pub fn file_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.results.iter().map(|r| r.file_path.clone()).collect();
        names.dedup();
        names
    }
}

/// The lines without their ends.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).enumerate()
}

/// The part of a line around a match, not longer than a row can show.
fn excerpt(line: &str, column: usize) -> String {
    let indent = line.len() - line.trim_start().len();
    let ahead = &line[indent.min(column)..column];
    let mut out = String::new();
    let mut from = column - ahead.len();
    if ahead.chars().count() > 24 {
        // A few characters before the match, whole words if possible
        from = column - ahead.chars().rev().take(16).map(char::len_utf8).sum::<usize>();
        from += line[from..column].find(' ').map_or(0, |i| i + 1);
        out.push('…');
    }
    out.extend(line[from..].chars().take(160));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpts() {
        assert_eq!(excerpt("    let a = 1;", 8), "let a = 1;");
        let long = "ä".repeat(300);
        let part = excerpt(&long, 400);
        assert_eq!(part.chars().count(), 1 + 16 + 100);
        assert_eq!(excerpt("add_executable(program src/main.c src/average.c)", 38), "…src/main.c src/average.c)");
        assert_eq!(excerpt("  x", 1), " x");
        assert_eq!(excerpt("", 0), "");
    }

    #[test]
    fn folders() {
        let list = |folder: &str| match folder {
            "/p" => Vec::from([("src".into(), true), ("target".into(), true), ("b".into(), false), ("a".into(), false)]),
            "/p/src" => Vec::from([("c".into(), false)]),
            _ => panic!("{folder}"),
        };
        let mut search = Search::new("/p", "x", 0).unwrap();
        while search.step(list, |_| Some("x".into())) {}
        assert_eq!(search.file_names(), ["/p/a", "/p/b", "/p/src/c"]);
    }

    #[test]
    fn patterns() {
        use super::super::text_find::{FIND_PATTERN, FIND_WORD};
        let edits = |text: &str, flags, line: &str, new: &str| Search::new("/", text, flags).unwrap().edits(line, new);
        // Signs only mean something together with a pattern.
        assert_eq!(edits("a.", 0, "a. ab", "$&\\n"), [(0, 0, 2, "$&\\n".into())]);
        assert_eq!(edits("a(.)", FIND_PATTERN, "a. ab", "$1"), [(0, 0, 2, ".".into()), (0, 3, 5, "b".into())]);
        let words = edits(r"[a-z]\d", FIND_WORD | FIND_PATTERN, "a1 b22 xa3 A4", "");
        assert_eq!(words.iter().map(|e| e.1).collect::<Vec<_>>(), [0, 11]);
        assert!(Search::new("/", "(", FIND_PATTERN).is_none());
        assert!(Search::new("/", "", FIND_PATTERN).is_none());
    }

    #[test]
    fn lines_and_places() {
        let mut search = Search::new("/", "über", 0).unwrap();
        search.look_into("a", "Über über\n\nnichts\nx über");
        let rows: Vec<_> = search.results.iter().map(|r| (r.line_number, r.column)).collect();
        assert_eq!(rows, [(1, 0), (4, 2)]);
        assert_eq!((search.matches, search.full), (3, false));
        assert_eq!(search.edits("Über über", "u"), [(0, 0, 5, "u".into()), (0, 6, 11, "u".into())]);
        let pattern = Search::new("/", r"(\w)\)$", super::super::text_find::FIND_PATTERN).unwrap();
        assert_eq!(pattern.edits("f(a)\r\ng(b)", "$1;)"), [(0, 2, 4, "a;)".into()), (1, 2, 4, "b;)".into())]);
        search.look_into("b", &"über\n".repeat(LIMIT));
        assert_eq!((search.results.len(), search.full), (LIMIT, true));
        assert_eq!(search.file_names(), ["a", "b"]);
        assert!(Search::new("/", "", 0).is_none());
    }
}
