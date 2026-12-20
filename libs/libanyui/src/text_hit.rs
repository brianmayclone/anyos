//! Map a horizontal text position to a UTF-8 byte boundary.
pub(crate) fn nearest(text: &[u8], x: i32, width: impl Fn(usize) -> u32) -> usize {
    if x <= 0 {
        return 0;
    }
    let (mut prev, mut left) = (0, 0);
    for end in 1..=text.len() {
        if end < text.len() && text[end] & 0xc0 == 0x80 {
            continue;
        }
        let right = width(end);
        if (x as u32) < right {
            let midpoint = left + (right - left) / 2;
            return if (x as u32) < midpoint { prev } else { end };
        }
        prev = end;
        left = right;
    }
    text.len()
}
