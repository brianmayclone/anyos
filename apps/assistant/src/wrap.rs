extern crate alloc;
use alloc::string::String;

/// TextArea scrolls vertically and clips horizontally. Only insert line
/// breaks in the presentation copy. Keep blank lines and indentation.
pub fn for_display(text: &str, width: u32, measure: impl Fn(&str) -> u32) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, mut line) in text.split('\n').enumerate() {
        if index != 0 {
            out.push('\n');
        }
        while !line.is_empty() {
            // Bound the text passed to the font engine even for very long
            // URLs. Always advance by at least one complete character.
            let mut end = line.floor_char_boundary(256.min(line.len()));
            if measure(&line[..end]) > width {
                let mut lo = line.ceil_char_boundary(1);
                let mut hi = end;
                while lo < hi {
                    let mid = line.ceil_char_boundary((lo + hi).div_ceil(2));
                    if measure(&line[..mid]) <= width {
                        lo = mid;
                    } else {
                        hi = line.floor_char_boundary(mid - 1);
                    }
                }
                end = lo;
            }
            if end < line.len() {
                if let Some((i, c)) = line[..end].rmatch_indices(char::is_whitespace).next() {
                    if !line[..i].trim().is_empty() {
                        end = i + c.len();
                    }
                }
                out.push_str(&line[..end]);
                out.push('\n');
                line = &line[end..];
            } else {
                out.push_str(line);
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(s: &str) -> u32 {
        s.chars().count() as u32
    }

    #[test]
    fn keeps_layout_and_prefers_spaces() {
        assert_eq!(for_display("ab cd\n\n  ü\n", 4, count), "ab \ncd\n\n  ü\n");
        assert_eq!(for_display("WWW", 4, |s| 2 * count(s)), "WW\nW");
    }

    #[test]
    fn wraps_long_unbroken_unicode() {
        let text = "🙂界".repeat(300);
        let wrapped = for_display(&text, 7, count);
        assert!(wrapped.lines().all(|l| count(l) <= 7));
        assert_eq!(wrapped.replace('\n', ""), text);
        assert_eq!(for_display("🙂é", 0, count), "🙂\né");
    }
}
