//! Places in a file where a merge could not decide. Git writes both versions
//! into the file, between lines with markers.
use alloc::string::String;
use alloc::vec::Vec;

/// Lines of one place, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// Line with "<<<<<<<". The version of the current branch follows.
    pub start: usize,
    /// Line behind that version, "|||||||" or "=======".
    ours_end: usize,
    /// Line with "=======". The other version follows.
    middle: usize,
    /// Line with ">>>>>>>".
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    Both,
}

fn is_marker(line: &str, sign: u8) -> bool {
    let line = line.trim_end_matches('\r').as_bytes();
    line.len() >= 7 && line[..7].iter().all(|&b| b == sign) && line.get(7).is_none_or(|&b| b == b' ')
}

pub fn find(text: &str) -> Vec<Conflict> {
    let mut found = Vec::new();
    let (mut start, mut ours_end, mut middle) = (None, None, None);
    for (i, line) in text.split('\n').enumerate() {
        if is_marker(line, b'<') {
            (start, ours_end, middle) = (Some(i), None, None);
        } else if start.is_none() {
            continue;
        } else if is_marker(line, b'|') && ours_end.is_none() {
            ours_end = Some(i);
        } else if is_marker(line, b'=') && middle.is_none() {
            middle = Some(i);
        } else if is_marker(line, b'>') {
            if let (Some(start), Some(middle)) = (start.take(), middle.take()) {
                found.push(Conflict { start, ours_end: ours_end.unwrap_or(middle), middle, end: i });
            }
        }
    }
    found
}

/// What takes the place of the lines from `start` to `end`, each with its end
/// of line.
pub fn resolve(text: &str, conflict: &Conflict, choice: Choice) -> String {
    let ours = conflict.start + 1..conflict.ours_end;
    let theirs = conflict.middle + 1..conflict.end;
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate().take(conflict.end) {
        if ours.contains(&i) && choice != Choice::Theirs || theirs.contains(&i) && choice != Choice::Ours {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The place at the cursor, else the next one, else the last one.
pub fn at(conflicts: &[Conflict], line: usize) -> Option<usize> {
    conflicts.iter().position(|c| line <= c.end).or(conflicts.len().checked_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "a\n<<<<<<< HEAD\nb\n=======\nc\nd\n>>>>>>> other\ne\n<<<<<<< HEAD\nf\n||||||| 123\ng\n=======\n>>>>>>> other\n";

    #[test]
    fn finds_and_resolves() {
        let found = find(TEXT);
        assert_eq!(found.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(), [(1, 6), (8, 13)]);
        assert_eq!(resolve(TEXT, &found[0], Choice::Ours), "b\n");
        assert_eq!(resolve(TEXT, &found[0], Choice::Theirs), "c\nd\n");
        assert_eq!(resolve(TEXT, &found[0], Choice::Both), "b\nc\nd\n");
        assert_eq!(resolve(TEXT, &found[1], Choice::Ours), "f\n");
        assert_eq!(resolve(TEXT, &found[1], Choice::Theirs), "");
        assert_eq!((at(&found, 0), at(&found, 7), at(&found, 20), at(&[], 0)), (Some(0), Some(1), Some(1), None));
    }

    #[test]
    fn text_with_similar_lines() {
        assert!(find("Title\n=======\n<<<<<<<< x\n>>>>>>> a\n").is_empty());
        assert!(find("<<<<<<< a\n=======\n").is_empty());
        let windows = "<<<<<<< a\r\nx\r\n=======\r\ny\r\n>>>>>>> b\r\n";
        assert_eq!(resolve(windows, &find(windows)[0], Choice::Theirs), "y\r\n");
    }
}
