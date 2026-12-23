//! Where a byte of a UTF-8 line stands on screen in a fixed-width font.

use alloc::vec::Vec;

/// Screen column of the byte `col`. Tabs reach to the next multiple of `tab`.
pub(crate) fn screen_column(line: &[u8], col: usize, tab: usize) -> usize {
    let end = col.min(line.len());
    let shown = line[..end].iter().fold(0, |x, b| x + width(*b, x, tab));
    shown + col - end
}

/// The byte whose character covers the screen column, or the line's end.
pub(crate) fn byte_at(line: &[u8], column: usize, tab: usize) -> usize {
    let mut x = 0;
    for (i, b) in line.iter().enumerate() {
        x += width(*b, x, tab);
        if x > column {
            return i;
        }
    }
    line.len()
}

fn width(b: u8, x: usize, tab: usize) -> usize {
    match b {
        b'\t' => tab.max(1) - x % tab.max(1),
        _ => !continues(b) as usize,
    }
}

fn continues(b: u8) -> bool {
    b & 0xC0 == 0x80
}

pub(crate) fn previous_char(line: &[u8], col: usize) -> usize {
    (0..col.min(line.len())).rev().find(|i| !continues(line[*i])).unwrap_or(0)
}

pub(crate) fn next_char(line: &[u8], col: usize) -> usize {
    (col + 1..line.len()).find(|i| !continues(line[*i])).unwrap_or(line.len())
}

/// Letters, spaces and signs each form their own words.
pub(crate) fn class(b: u8) -> u8 {
    match b {
        b' ' | b'\t' => 0,
        b'_' | 0x80.. => 1,
        _ if b.is_ascii_alphanumeric() => 1,
        _ => 2,
    }
}

pub(crate) fn previous_word(line: &[u8], col: usize) -> usize {
    let mut i = col.min(line.len());
    while i > 0 && class(line[i - 1]) == 0 {
        i -= 1;
    }
    let kind = if i > 0 { class(line[i - 1]) } else { 0 };
    while i > 0 && class(line[i - 1]) == kind {
        i -= 1;
    }
    i
}

pub(crate) fn next_word(line: &[u8], col: usize) -> usize {
    let mut i = col.min(line.len());
    let kind = line.get(i).map_or(0, |b| class(*b));
    while i < line.len() && class(line[i]) == kind {
        i += 1;
    }
    while i < line.len() && class(line[i]) == 0 {
        i += 1;
    }
    i
}

pub(crate) fn indentation(line: &[u8]) -> usize {
    line.iter().take_while(|b| class(**b) == 0).count()
}

/// The row whose bracket `close` ends, looking up from the line above `row`.
pub(crate) fn opening_row(lines: &[Vec<u8>], row: usize, close: u8) -> Option<usize> {
    let open = match close {
        b'}' => b'{',
        b']' => b'[',
        b')' => b'(',
        _ => return None,
    };
    let mut depth = 0;
    for row in (0..row).rev() {
        for b in lines[row].iter().rev() {
            if *b == close {
                depth += 1;
            } else if *b == open {
                if depth == 0 {
                    return Some(row);
                }
                depth -= 1;
            }
        }
    }
    None
}

/// Braces that `line` opens and leaves open, given those open before it.
fn open_braces(line: &[u8], before: usize) -> usize {
    line.iter().fold(before, |depth, b| match b {
        b'{' => depth + 1,
        b'}' => depth.saturating_sub(1),
        _ => depth,
    })
}

fn blank(line: &[u8]) -> bool {
    indentation(line) == line.len()
}

/// Whether the lines below `row` belong to it and can be folded away.
pub(crate) fn opens_block(lines: &[Vec<u8>], row: usize) -> bool {
    let Some(line) = lines.get(row) else { return false };
    if open_braces(line, 0) > 0 {
        return true;
    }
    line.trim_ascii_end().ends_with(b":")
        && lines[row + 1..].iter().find(|l| !blank(l)).is_some_and(|l| indentation(l) > indentation(line))
}

/// The last row of the block that begins at `start`.
pub(crate) fn block_end(lines: &[Vec<u8>], start: usize) -> Option<usize> {
    if !opens_block(lines, start) {
        return None;
    }
    let mut depth = open_braces(&lines[start], 0);
    if depth == 0 {
        let outside = |l: &Vec<u8>| !blank(l) && indentation(l) <= indentation(&lines[start]);
        let end = lines[start + 1..].iter().position(outside).map_or(lines.len(), |n| start + 1 + n);
        return (start..end).rev().find(|row| !blank(&lines[*row]));
    }
    for (row, line) in lines.iter().enumerate().skip(start + 1) {
        for b in line {
            depth = open_braces(&[*b], depth);
            if depth == 0 {
                return Some(row);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_end_where_they_are_closed() {
        let rows = |text: &str| -> Vec<Vec<u8>> { text.lines().map(|l| l.as_bytes().to_vec()).collect() };
        let c = rows("enum { A };\nif a {\n  { }\n} else {\n  { b }\n  { c }\n}\nend {");
        let found: Vec<_> = (0..c.len()).map(|row| block_end(&c, row)).collect();
        assert_eq!(found, [None, Some(3), None, Some(6), None, None, None, None]);
        let python = rows("# note:\ndef a():\n  b\n\n  c\n\nd");
        assert_eq!([0, 1, 2, 6].map(|row| block_end(&python, row)), [None, Some(4), None, None]);
    }

    #[test]
    fn a_closing_bracket_finds_its_line() {
        let lines: Vec<Vec<u8>> =
            ["fn a() {", "    if b {", "        c(1);", "    }", "    ", "}"].iter().map(|l| l.as_bytes().to_vec()).collect();
        assert_eq!(opening_row(&lines, 3, b'}'), Some(1));
        assert_eq!(opening_row(&lines, 4, b'}'), Some(0));
        assert_eq!(opening_row(&lines, 4, b')'), None);
        assert_eq!(opening_row(&lines, 4, b'x'), None);
    }

    #[test]
    fn tabs_and_umlauts_have_their_width() {
        let line = "\ta\tüb".as_bytes();
        let at: Vec<usize> = [0, 1, 2, 3, 5, 6, 8].iter().map(|c| screen_column(line, *c, 4)).collect();
        assert_eq!(at, [0, 4, 5, 8, 9, 10, 12]);
        let back: Vec<usize> = [0, 3, 4, 5, 7, 8, 9, 10].iter().map(|c| byte_at(line, *c, 4)).collect();
        assert_eq!(back, [0, 0, 1, 2, 2, 3, 5, 6]);
    }

    #[test]
    fn steps_never_split_a_character() {
        let line = "aü€".as_bytes();
        assert_eq!((next_char(line, 0), next_char(line, 1), next_char(line, 3), next_char(line, 6)), (1, 3, 6, 6));
        assert_eq!((previous_char(line, 6), previous_char(line, 3), previous_char(line, 0)), (3, 1, 0));
    }

    #[test]
    fn words() {
        let line = "  let grün = a_b(1);".as_bytes();
        let mut stops = vec![0];
        while *stops.last().unwrap() < line.len() {
            stops.push(next_word(line, *stops.last().unwrap()));
        }
        assert_eq!(stops, [0, 2, 6, 12, 14, 17, 18, 19, 21]);
        assert_eq!((previous_word(line, 14), previous_word(line, 12), previous_word(line, 2)), (12, 6, 0));
        assert_eq!(indentation(line), 2);
    }
}
