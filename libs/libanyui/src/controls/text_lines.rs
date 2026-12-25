//! Changes of whole lines: moving, copying, deleting and commenting out.

use super::text_columns::{class, indentation};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum LineCommand {
    Up,
    Down,
    Duplicate,
    Delete,
    Comment,
}

impl LineCommand {
    pub(crate) fn from_number(number: u32) -> Option<Self> {
        Some(match number {
            0 => Self::Up,
            1 => Self::Down,
            2 => Self::Duplicate,
            3 => Self::Delete,
            4 => Self::Comment,
            _ => return None,
        })
    }
}

/// How a language marks comments. An empty sign means that it has none.
#[derive(Clone, Copy)]
pub(crate) struct Signs<'a> {
    pub line: &'a [u8],
    pub start: &'a [u8],
    pub end: &'a [u8],
}

/// In `row`, `old` bytes at `at` became `new` bytes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Change {
    pub row: usize,
    pub at: usize,
    pub old: usize,
    pub new: usize,
}

impl Change {
    /// Where the byte `col` of the line stands now.
    pub(crate) fn follow(&self, row: usize, col: usize) -> usize {
        if row != self.row || col < self.at {
            col
        } else {
            (col + self.new).saturating_sub(self.old).max(self.at)
        }
    }
}

/// Moves, copies or deletes the lines `first..=last`. Returns by how many rows
/// the caret goes along, or None if there is nothing to do.
pub(crate) fn arrange(lines: &mut Vec<Vec<u8>>, first: usize, last: usize, command: LineCommand) -> Option<isize> {
    match command {
        LineCommand::Up if first > 0 => {
            lines[first - 1..=last].rotate_left(1);
            Some(-1)
        }
        LineCommand::Down if last + 1 < lines.len() => {
            lines[first..=last + 1].rotate_right(1);
            Some(1)
        }
        LineCommand::Duplicate => {
            let copy = lines[first..=last].to_vec();
            lines.splice(last + 1..last + 1, copy);
            Some((last + 1 - first) as isize)
        }
        LineCommand::Delete if lines.len() > 1 || !lines[0].is_empty() => {
            lines.drain(first..=last);
            if lines.is_empty() {
                lines.push(Vec::new());
            }
            Some(0)
        }
        _ => None,
    }
}

/// Comments the lines `first..=last` out, or in again if all of them are
/// comments already. Empty lines stay as they are.
pub(crate) fn toggle_comment(lines: &mut [Vec<u8>], first: usize, last: usize, signs: Signs) -> Vec<Change> {
    let whole = !signs.line.is_empty();
    let sign = if whole { signs.line } else { signs.start };
    let mut changes = Vec::new();
    if sign.is_empty() {
        return changes;
    }
    let rows: Vec<usize> = (first..=last).filter(|r| !lines[*r].trim_ascii().is_empty()).collect();
    let commented = |line: &Vec<u8>| {
        let text = line.trim_ascii();
        text.starts_with(sign) && (whole || text.len() >= sign.len() + signs.end.len() && text.ends_with(signs.end))
    };
    let off = rows.iter().all(|r| commented(&lines[*r]));
    // The signs of a block stand below each other.
    let column = rows.iter().map(|r| indentation(&lines[*r])).min().unwrap_or(0);
    for row in rows {
        let line = &mut lines[row];
        if off {
            if !whole {
                let end = line.trim_ascii_end().len();
                let text = line[..end - signs.end.len()].trim_ascii_end().len();
                // Nothing but the two signs: the spaces go with the first one.
                line.drain(text.max(indentation(line) + sign.len())..end);
            }
            let at = indentation(line);
            let space = line.get(at + sign.len()) == Some(&b' ');
            let old = sign.len() + space as usize;
            line.drain(at..at + old);
            changes.push(Change { row, at, old, new: 0 });
        } else {
            if !whole {
                let end = line.trim_ascii_end().len();
                line.splice(end..end, signs.end.iter().copied());
                line.insert(end, b' ');
            }
            line.splice(column..column, sign.iter().copied().chain([b' ']));
            changes.push(Change { row, at: column, old: 0, new: sign.len() + 1 });
        }
    }
    changes
}

/// The name that the bytes `from..to` of a line stand in or at. Numbers are
/// no names, and neither is a part of a name that is selected.
pub(crate) fn name_at(line: &[u8], from: usize, to: usize) -> Option<&[u8]> {
    let (from, to) = (from.min(line.len()), to.min(line.len()));
    let start = from - line[..from].iter().rev().take_while(|b| class(**b) == 1).count();
    let end = to + line[to..].iter().take_while(|b| class(**b) == 1).count();
    let name = &line[start..end];
    let fits = from == to || (from, to) == (start, end);
    (fits && !name.is_empty() && !name[0].is_ascii_digit() && name.iter().all(|b| class(*b) == 1)).then_some(name)
}

/// Where `name` stands in the line as a whole word.
pub(crate) fn same_names<'a>(line: &'a [u8], name: &'a [u8]) -> impl Iterator<Item = (usize, usize)> + 'a {
    let mut at = 0;
    core::iter::from_fn(move || {
        while at < line.len() {
            let start = at + line[at..].iter().take_while(|b| class(**b) != 1).count();
            at = start + line[start..].iter().take_while(|b| class(**b) == 1).count();
            if start < at && &line[start..at] == name {
                return Some((start, at));
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Signs = Signs { line: b"//", start: b"/*", end: b"*/" };
    const HTML: Signs = Signs { line: b"", start: b"<!--", end: b"-->" };

    fn lines(text: &str) -> Vec<Vec<u8>> {
        text.split('\n').map(|l| l.as_bytes().to_vec()).collect()
    }
    fn arranged(text: &str, first: usize, last: usize, command: LineCommand) -> (String, Option<isize>) {
        let mut all = lines(text);
        let moved = arrange(&mut all, first, last, command);
        (String::from_utf8(all.join(&b'\n')).unwrap(), moved)
    }
    fn toggled(text: &str, last: usize, signs: Signs) -> String {
        let mut all = lines(text);
        toggle_comment(&mut all, 0, last, signs);
        String::from_utf8(all.join(&b'\n')).unwrap()
    }

    #[test]
    fn lines_move_and_stop_at_the_ends() {
        assert_eq!(arranged("a\nb\nc\nd", 1, 2, LineCommand::Up), ("b\nc\na\nd".into(), Some(-1)));
        assert_eq!(arranged("a\nb\nc\nd", 1, 2, LineCommand::Down), ("a\nd\nb\nc".into(), Some(1)));
        assert_eq!(arranged("a\nb", 0, 0, LineCommand::Up).1, None);
        assert_eq!(arranged("a\nb", 1, 1, LineCommand::Down).1, None);
    }

    #[test]
    fn lines_are_copied_and_deleted() {
        assert_eq!(arranged("a\nb\nc", 0, 1, LineCommand::Duplicate), ("a\nb\na\nb\nc".into(), Some(2)));
        assert_eq!(arranged("a\nb\nc", 1, 2, LineCommand::Delete), ("a".into(), Some(0)));
        assert_eq!(arranged("a", 0, 0, LineCommand::Delete), ("".into(), Some(0)));
        assert_eq!(arranged("", 0, 0, LineCommand::Delete).1, None);
    }

    #[test]
    fn comments_go_on_and_off() {
        let code = "    a();\n\n      b();";
        let out = "    // a();\n\n    //   b();";
        assert_eq!(toggled(code, 2, C), out);
        assert_eq!(toggled(out, 2, C), code);
        // One line is no comment yet, so all get one more sign.
        assert_eq!(toggled("//a\nb", 1, C), "// //a\n// b");
        assert_eq!(toggled("//a", 0, C), "a");
    }

    #[test]
    fn comments_with_two_signs() {
        assert_eq!(toggled("  <p>x</p>", 0, HTML), "  <!-- <p>x</p> -->");
        assert_eq!(toggled("  <!-- <p>x</p> -->", 0, HTML), "  <p>x</p>");
        assert_eq!(toggled("<!---->", 0, HTML), "");
        assert_eq!(toggled("<!-- -->", 0, HTML), "");
        assert_eq!(toggled("<!-->", 0, HTML), "<!-- <!--> -->");
        assert_eq!(toggled("text", 0, Signs { line: b"", start: b"", end: b"" }), "text");
    }

    #[test]
    fn the_caret_stays_at_its_text() {
        let on = Change { row: 3, at: 4, old: 0, new: 3 };
        assert_eq!((on.follow(3, 2), on.follow(3, 4), on.follow(3, 9), on.follow(2, 9)), (2, 7, 12, 9));
        let off = Change { row: 3, at: 4, old: 3, new: 0 };
        assert_eq!((off.follow(3, 5), off.follow(3, 9)), (4, 6));
    }

    #[test]
    fn names_are_found_as_whole_words() {
        let line = b"sum = sum2 + sum(9)";
        assert_eq!(name_at(line, 1, 1), Some(&b"sum"[..]));
        assert_eq!(name_at(line, 3, 3), Some(&b"sum"[..]));
        assert_eq!(name_at(line, 0, 3), Some(&b"sum"[..]));
        assert_eq!(name_at(line, 0, 2), None);
        assert_eq!(name_at(line, 0, 5), None);
        assert_eq!(name_at(line, 17, 17), None);
        assert_eq!(name_at(line, 5, 5), None);
        assert_eq!(same_names(line, b"sum").collect::<Vec<_>>(), [(0, 3), (13, 16)]);
    }
}
