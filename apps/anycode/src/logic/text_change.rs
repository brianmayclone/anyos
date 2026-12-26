//! The one place in which two texts differ.

/// Where the old text differs, as bytes, and what stands there now.
pub fn between<'a>(old: &str, new: &'a str) -> (usize, usize, &'a str) {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let most = a.len().min(b.len());
    let mut start = same(most, |at, n| a[at..at + n] == b[at..at + n]);
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let (x, y) = (a.len(), b.len());
    let mut end = same(most - start, |at, n| a[x - at - n..x - at] == b[y - at - n..y - at]);
    while !old.is_char_boundary(x - end) || !new.is_char_boundary(y - end) {
        end -= 1;
    }
    (start, x - end, &new[start..y - end])
}

/// How far two texts are equal. Asks for large pieces first.
fn same(most: usize, equal: impl Fn(usize, usize) -> bool) -> usize {
    let mut at = 0;
    for size in [4096, 64, 1] {
        while at + size <= most && equal(at, size) {
            at += size;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_change_makes_the_new_text() {
        let long = "one line of the text\n".repeat(1000);
        let texts = [
            String::new(), "a".into(), "aa".into(), "aaa".into(), "aba".into(), "ä".into(), "ö".into(), "äö".into(), "öä".into(), "ä𝄞".into(),
            "é".into(), "x\ny".into(), "x\n\ny".into(), long.clone(), long.replacen("of", "off", 1), format!("{long}end"), format!("start{long}"), long[21..].into(),
        ];
        for old in &texts {
            for new in &texts {
                let (start, end, text) = between(old, new);
                assert_eq!(format!("{}{}{}", &old[..start], text, &old[end..]), *new);
            }
        }
        assert_eq!(between(&long, &long.replacen("of", "off", 1)), (11, 11, "f"));
    }
}
