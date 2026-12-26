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

/// One version of the whole file.
pub struct Side {
    pub text: String,
    /// First line and number of lines of every place.
    pub places: Vec<(usize, usize)>,
}

/// The file as if every place were decided for this version.
pub fn side(text: &str, found: &[Conflict], choice: Choice) -> Side {
    let mut side = Side { text: String::new(), places: Vec::new() };
    let mut places = found.iter().peekable();
    let (mut line, mut behind) = (0, 0);
    for (i, content) in text.split('\n').enumerate() {
        if let Some(place) = places.next_if(|place| place.start == i) {
            let new = resolve(text, place, choice);
            let lines = new.matches('\n').count();
            side.places.push((line, lines));
            side.text.push_str(&new);
            line += lines;
            behind = place.end + 1;
        }
        if i >= behind {
            side.text.push_str(content);
            side.text.push('\n');
            line += 1;
        }
    }
    // What comes behind the last end of line is no line of its own.
    side.text.pop();
    side
}

/// What the current branch and the other one have at this place.
pub fn versions(text: &str, conflict: &Conflict) -> [String; 2] {
    [Choice::Ours, Choice::Theirs].map(|choice| resolve(text, conflict, choice))
}

/// Which place of the beginning each of those is that are left. The user may
/// have changed one of them, then nobody knows.
pub fn origins(places: &[[String; 2]], left: &[[String; 2]]) -> Vec<Option<usize>> {
    let mut from = 0;
    left.iter().map(|now| {
        let at = from + places.get(from..)?.iter().position(|place| place == now)?;
        from = at + 1;
        Some(at)
    }).collect()
}

/// How Git calls both versions, such as names of branches.
pub fn names<'a>(text: &'a str, conflict: &Conflict) -> [&'a str; 2] {
    [conflict.start, conflict.end].map(|line| text.split('\n').nth(line).and_then(|l| l.get(7..)).unwrap_or("").trim())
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
    fn both_versions_as_whole_files() {
        let found = find(TEXT);
        let ours = side(TEXT, &found, Choice::Ours);
        assert_eq!((ours.text.as_str(), &ours.places[..]), ("a\nb\ne\nf\n", &[(1, 1), (3, 1)][..]));
        let theirs = side(TEXT, &found, Choice::Theirs);
        assert_eq!((theirs.text.as_str(), &theirs.places[..]), ("a\nc\nd\ne\n", &[(1, 2), (4, 0)][..]));
        assert_eq!(side("a\nb", &[], Choice::Ours).text, "a\nb");
        assert_eq!(names(TEXT, &found[0]), ["HEAD", "other"]);
    }

    #[test]
    fn places_that_are_left() {
        let pair = |a: &str, b: &str| [String::from(a), String::from(b)];
        let all = [pair("a", "b"), pair("c", "d"), pair("a", "b")];
        assert_eq!(origins(&all, &all), [Some(0), Some(1), Some(2)]);
        assert_eq!(origins(&all, &all[1..]), [Some(1), Some(2)]);
        assert_eq!(origins(&all, &[pair("x", "d"), pair("a", "b")]), [None, Some(0)]);
        assert!(origins(&all, &[]).is_empty());
    }

    #[test]
    fn text_with_similar_lines() {
        assert!(find("Title\n=======\n<<<<<<<< x\n>>>>>>> a\n").is_empty());
        assert!(find("<<<<<<< a\n=======\n").is_empty());
        let windows = "<<<<<<< a\r\nx\r\n=======\r\ny\r\n>>>>>>> b\r\n";
        assert_eq!(resolve(windows, &find(windows)[0], Choice::Theirs), "y\r\n");
    }
}
