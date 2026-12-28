//! Shows tabs with the chosen width, and spaces as visible signs.

use anyos_std::{String, Vec};

pub(crate) fn expand_tabs(line: &str, tw: usize) -> String {
    if !line.contains('\t') {
        return String::from(line);
    }
    let mut result = String::new();
    let mut col = 0usize;
    for c in line.chars() {
        if c == '\t' {
            let spaces = tw - (col % tw);
            for _ in 0..spaces {
                result.push(' ');
            }
            col += spaces;
        } else {
            result.push(c);
            col += 1;
        }
    }
    result
}

/// Transform a line for whitespace-visible mode.
/// Tabs become `>` + padding spaces, trailing spaces become `·` (dot).
/// Returns (transformed_string, marker_byte_positions) where markers are
/// byte indices that should be rendered in a dim color.
pub(crate) fn make_whitespace_visible(line: &str, tw: usize) -> (String, Vec<usize>) {
    let mut result = String::new();
    let mut markers: Vec<usize> = Vec::new();
    let mut col = 0usize;

    for &b in line.as_bytes() {
        if b == b'\t' {
            let spaces = tw - (col % tw);
            markers.push(result.len());
            result.push('>');
            col += 1;
            for _ in 1..spaces {
                markers.push(result.len());
                result.push(' ');
                col += 1;
            }
        } else {
            result.push(b as char);
            col += 1;
        }
    }

    // Replace trailing spaces with dots
    let rb = result.as_bytes();
    let mut end = rb.len();
    while end > 0 && rb[end - 1] == b' ' {
        end -= 1;
    }
    if end < rb.len() {
        let prefix = String::from(&result[..end]);
        let count = rb.len() - end;
        result = prefix;
        for _ in 0..count {
            markers.push(result.len());
            result.push('.');
        }
    }

    (result, markers)
}
