//! Where a byte of a UTF-8 line stands on screen in a fixed-width font.

use alloc::vec::Vec;

use anyos_std::char_width::char_width;

/// Screen column of the byte `col`. Tabs reach to the next multiple of `tab`.
pub(crate) fn screen_column(line: &[u8], col: usize, tab: usize) -> usize {
    let end = col.min(line.len());
    let shown = (0..end).fold(0, |x, i| x + width(line, i, x, tab));
    shown + col - end
}

/// The byte whose character covers the screen column, or the line's end.
pub(crate) fn byte_at(line: &[u8], column: usize, tab: usize) -> usize {
    let mut x = 0;
    for i in 0..line.len() {
        x += width(line, i, x, tab);
        if x > column {
            return i;
        }
    }
    line.len()
}

/// Columns of the character that begins at the byte `i`, which stands at `x`.
/// None for the other bytes of a character.
pub(crate) fn width(line: &[u8], i: usize, x: usize, tab: usize) -> usize {
    match line[i] {
        b'\t' => tab.max(1) - x % tab.max(1),
        0..=0x7f => 1,
        b if continues(b) => 0,
        _ => letter_width(&line[i..]),
    }
}

/// As wide as libfont draws it: emoji take two columns, also those that only
/// the selector behind them turns into one.
fn letter_width(text: &[u8]) -> usize {
    const SELECTOR: &[u8] = "\u{fe0f}".as_bytes();
    let end = (1..text.len()).find(|i| !continues(text[*i])).unwrap_or(text.len());
    let Some(letter) = core::str::from_utf8(&text[..end]).ok().and_then(|t| t.chars().next()) else { return 1 };
    match letter {
        // Drawn as nothing.
        '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}'
        | '\u{20e3}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' => 0,
        '\u{1f000}'.. => 2,
        '\u{a1}'.. if text[end..].starts_with(SELECTOR) => 2,
        _ => char_width(letter).max(1) as usize,
    }
}

/// Whether the text has to be drawn anew from byte `i`, because the character
/// before it does not have the width of one letter.
pub(crate) fn realigns(line: &[u8], i: usize) -> bool {
    if i == 0 || i >= line.len() || line[i - 1] < 0x80 || width(line, i, 0, 1) == 0 {
        return false;
    }
    let mut before = previous_char(line, i);
    while before > 0 && width(line, before, 0, 1) == 0 {
        before = previous_char(line, before);
    }
    width(line, before, 0, 1) != 1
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
    fn emoji_take_two_columns() {
        let line = "a😀\"❤️b漢c👨‍👩x".as_bytes();
        let text = core::str::from_utf8(line).unwrap();
        let at: Vec<(char, usize)> = text.char_indices().map(|(i, c)| (c, screen_column(line, i, 4))).collect();
        let of = |c: char| at.iter().find(|(l, _)| *l == c).unwrap().1;
        assert_eq!(['a', '😀', '"', '❤', 'b', '漢', 'c', '👨', '👩', 'x'].map(of), [0, 1, 3, 4, 6, 7, 9, 10, 12, 14]);
        assert_eq!([0, 1, 2, 3, 4].map(|c| byte_at(line, c, 4)), [0, 1, 1, 5, 6]);
        let cuts: String = text.char_indices().filter(|(i, _)| realigns(line, *i)).map(|(_, c)| c).collect();
        assert_eq!(cuts, "\"bc👩x");
        assert_eq!(width(b"\xff\xfe", 0, 0, 4), 1);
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
