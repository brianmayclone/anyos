// SPDX-License-Identifier: MIT
//! Lines borrow the original display text so mnemonic offsets remain valid.
extern crate alloc;
use alloc::vec::Vec;

fn lines(text: &str, width: u32, measure: impl Fn(&str) -> u32) -> Vec<(usize, &str)> {
    let mut result = Vec::new();
    let mut base = 0;
    for raw in text.split('\n') {
        let paragraph = raw.strip_suffix('\r').unwrap_or(raw);
        let mut start = 0;
        let mut end = 0;
        for part in paragraph.split_inclusive([' ', '\t']) {
            let next = end + part.len();
            let candidate = paragraph[start..next].trim_end_matches([' ', '\t']);
            if end > start && measure(candidate) > width {
                let line = paragraph[start..end].trim_end_matches([' ', '\t']);
                if !line.is_empty() {
                    result.push((base + start, line));
                }
                start = end;
            }
            end = next;
        }
        result.push((
            base + start,
            paragraph[start..].trim_end_matches([' ', '\t']),
        ));
        base += raw.len() + 1;
    }
    result
}

/// Keep the requested size when possible. A fallback font may be taller
/// than the dialog template expects, so try smaller sizes for wrapped text.
pub(crate) fn fit(
    text: &str,
    width: u32,
    height: u32,
    requested: u16,
    minimum: u16,
    measure: impl Fn(&str, u16) -> (u32, u32),
) -> Option<(Vec<(usize, &str)>, u16, u32)> {
    let layout = |size| {
        let rows = lines(text, width, |line| measure(line, size).0);
        let step = measure("Ag", size).1.max(1);
        (rows, size, step)
    };
    let fits = |rows: &[(usize, &str)], size, step: u32| {
        step.saturating_mul(rows.len() as u32) <= height
            && rows.iter().all(|(_, line)| measure(line, size).0 <= width)
    };
    let original = layout(requested);
    if original.0.len() == 1 && measure(original.0[0].1, requested).0 <= width {
        return None;
    }
    if requested <= minimum || fits(&original.0, original.1, original.2) {
        return Some(original);
    }
    let mut best = layout(minimum);
    let mut high = requested;
    while high - best.1 > 1 {
        let mid = best.1 + (high - best.1) / 2;
        let candidate = layout(mid);
        if fits(&candidate.0, candidate.1, candidate.2) {
            best = candidate;
        } else {
            high = mid;
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn find_buttons_keep_both_lines_at_each_scale() {
        for scale in [2, 3, 4] {
            for (text, cue) in [
                ("Find All in Current Document", "Document"),
                ("Find All in All Opened Documents", "Opened"),
            ] {
                let (lines, size, _) = fit(
                    text,
                    100 * scale,
                    20 * scale,
                    12 * scale as u16,
                    5 * scale as u16,
                    |line, size| (line.len() as u32 * u32::from(size) / 2, u32::from(size)),
                )
                .unwrap();
                assert_eq!(size, 10 * scale as u16);
                assert_eq!(lines.len(), 2);
                assert_eq!(
                    lines
                        .iter()
                        .map(|(_, line)| *line)
                        .collect::<Vec<_>>()
                        .join(" "),
                    text
                );
                let (offset, line) = lines[1];
                assert_eq!(&line[text.find(cue).unwrap() - offset..][..cue.len()], cue);
            }
        }
    }

    #[test]
    fn single_word_uses_the_largest_size_that_fits() {
        let (_, size, _) = fit("長い名前", 48, 20, 16, 10, |s, size| {
            (s.chars().count() as u32 * u32::from(size), u32::from(size))
        })
        .unwrap();
        assert_eq!(size, 12);
    }

    #[test]
    fn original_byte_offsets_survive_spaces_and_crlf() {
        let text = "Öffnen  文\r\nÖffnen";
        let result = lines(text, 6, |line| line.chars().count() as u32);
        assert_eq!(result, [(0, "Öffnen"), (9, "文"), (14, "Öffnen")]);
        assert!(fit("OK", 20, 20, 12, 10, |_, _| (12, 15)).is_none());
    }
}
