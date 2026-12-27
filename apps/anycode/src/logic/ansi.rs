//! Convert task output to plain text before rendering or parsing diagnostics.
//! A process owns its decoder because a pipe read can split an escape sequence.
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Default)]
pub enum PlainOutput {
    #[default]
    Text,
    Escape,
    Control,
    StringCommand,
    StringEscape,
}

impl PlainOutput {
    /// Compact a chunk in place, retaining UTF-8 bytes and line boundaries.
    pub fn filter(&mut self, data: &mut [u8]) -> usize {
        use PlainOutput::*;
        let mut written = 0;
        for i in 0..data.len() {
            let b = data[i];
            match (&*self, b) {
                (StringCommand | StringEscape, 7) | (StringEscape, b'\\') => *self = Text,
                (StringCommand | StringEscape, 27) => *self = StringEscape,
                (StringCommand | StringEscape, _) if b != b'\n' => *self = StringCommand,
                (_, 27) => *self = Escape,
                (Escape, b'[') => *self = Control,
                (Escape, b']') => *self = StringCommand,
                // Such as the choice of a character set, "ESC ( B".
                (Escape, 0x20..=0x2f) => {}
                (Escape, 0x30..=0x7e) | (Control, 0x40..=0x7e) => *self = Text,
                (Control, 0x20..=0x3f) => {}
                _ => {
                    *self = Text;
                    data[written] = b;
                    written += 1;
                }
            }
        }
        written
    }
}

/// Takes the text out of `bytes`. A character that is still incomplete at the
/// end stays there, unless nothing follows any more.
pub fn take_text(bytes: &mut Vec<u8>, last: bool) -> String {
    let start = bytes.iter().rposition(|b| b & 0xc0 != 0x80).unwrap_or(0);
    let cut = !last
        && bytes.len() - start < 4
        && core::str::from_utf8(&bytes[start..]).is_err_and(|e| e.error_len().is_none());
    let rest = if cut { bytes.split_off(start) } else { Vec::new() };
    String::from_utf8_lossy(&core::mem::replace(bytes, rest)).into_owned()
}

/// Adds `more` and forgets the oldest lines of a text that gets too long.
pub fn add_limited(text: &mut String, more: &str, limit: usize) {
    text.push_str(more);
    if text.len() > limit {
        let mut from = text.len() - limit / 2;
        while !text.is_char_boundary(from) {
            from += 1;
        }
        from += text[from..].find('\n').map_or(0, |n| n + 1);
        text.drain(..from);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn characters_survive_the_end_of_a_read() {
        let text = "Größe 5 € 😀!";
        for split in 0..=text.len() {
            let (first, second) = text.as_bytes().split_at(split);
            let mut bytes = first.to_vec();
            let mut result = take_text(&mut bytes, false);
            assert!(bytes.len() < 4);
            bytes.extend_from_slice(second);
            result += &take_text(&mut bytes, false);
            assert_eq!(result, text, "{split}");
        }
        let mut broken = b"a\xff\xc3".to_vec();
        assert_eq!(take_text(&mut broken, false), "a\u{fffd}");
        assert_eq!(take_text(&mut broken, true), "\u{fffd}");
        assert!(broken.is_empty());
    }

    #[test]
    fn endless_output_does_not_fill_the_memory() {
        let mut text = String::new();
        for n in 0..5000 {
            add_limited(&mut text, &format!("Zeile {n} ä\n"), 1000);
            assert!(text.len() <= 1000);
        }
        assert!(text.starts_with("Zeile ") && text.ends_with("Zeile 4999 ä\n"));
    }

    #[test]
    fn pipe_boundaries_do_not_leak_formatting() {
        let bytes =
            "Grüße\n\x1b[33m42\x1b[39m \x1b[1;31merror\x1b(B\x1b[m\n\x1b]8;;url\x1b\\link\x1b]8;;\x07"
                .as_bytes();
        for split in 0..=bytes.len() {
            let mut parser = PlainOutput::default();
            let mut result = Vec::new();
            for mut part in [bytes[..split].to_vec(), bytes[split..].to_vec()] {
                let n = parser.filter(&mut part);
                result.extend_from_slice(&part[..n]);
            }
            assert_eq!(result, "Grüße\n42 error\nlink".as_bytes());
        }
    }

    #[test]
    fn interrupted_sequences_do_not_hide_following_lines() {
        let mut parser = PlainOutput::default();
        let mut data = *b"\x1b[33\ntext\x1b]title\nmore";
        let n = parser.filter(&mut data);
        assert_eq!(&data[..n], b"\ntext\nmore");
    }
}
