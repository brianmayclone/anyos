//! Convert task output to plain text before rendering or parsing diagnostics.
//! A process owns its decoder because a pipe read can split an escape sequence.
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

#[cfg(test)]
mod tests {
    use super::*;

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
