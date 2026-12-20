//! Visual rows described by byte ranges in the original UTF-8 edit buffer.
//! An explicit newline or a wrapping space is between adjacent ranges.
pub(crate) fn rows<'a>(
    text: &'a [u8],
    wrap: Option<u32>,
    width: impl Fn(&[u8]) -> u32 + 'a,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let mut start = 0;
    let mut end = 0;
    core::iter::from_fn(move || {
        if start > text.len() {
            return None;
        }
        if start >= end {
            end = text[start..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(text.len(), |i| start + i);
        }
        let first = start;
        if let Some(limit) = wrap {
            // Search by doubling first, so repeated short lines need not
            // measure the entire remainder of a long paragraph each time.
            let mut fit = first;
            let mut high = end;
            while fit < high {
                let mut next = (fit + (fit - first + 1).min((high - fit).div_ceil(2))).min(high);
                while next < high && text[next] & 0xc0 == 0x80 {
                    next += 1;
                }
                if width(&text[first..next]) <= limit {
                    fit = next;
                } else {
                    high = next - 1;
                    while high > fit && text[high] & 0xc0 == 0x80 {
                        high -= 1;
                    }
                }
            }
            if fit < end {
                if let Some(i) = text[first..=fit]
                    .iter()
                    .rposition(|b| matches!(b, b' ' | b'\t'))
                    .filter(|&i| i > 0)
                {
                    start = first + i + 1;
                    return Some((first, first + i));
                }
                start = fit.max(first + 1);
                while start < end && text[start] & 0xc0 == 0x80 {
                    start += 1;
                }
                if start < end {
                    return Some((first, start));
                }
            }
        }
        start = end + 1;
        Some((first, end))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_byte_offsets() {
        let text = "a bcd\nüx\n".as_bytes();
        let measure = |s: &[u8]| core::str::from_utf8(s).unwrap().chars().count() as u32;
        assert!(rows(text, None, measure).eq([(0, 5), (6, 9), (10, 10)]));
        assert!(rows(text, Some(3), measure).eq([(0, 1), (2, 5), (6, 9), (10, 10)]));
        assert!(rows(&text[6..], Some(0), measure).eq([(0, 2), (2, 3), (4, 4)]));
    }
}
