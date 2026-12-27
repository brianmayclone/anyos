//! Which messages of the kernel are new since the last look at its buffer.
//!
//! The buffer holds the latest 32 KiB only. Once it is full its length never
//! changes again, so what was read last is searched in it.
use alloc::vec::Vec;

/// Lines carry their time, so this much is never there twice.
const TAIL: usize = 256;

pub struct Reader {
    /// The end of what was read last. Empty before the first message.
    tail: Vec<u8>,
}

impl Reader {
    /// Everything in `buffer` counts as read, also an unfinished line.
    pub fn new(buffer: &[u8]) -> Self {
        Reader { tail: buffer[buffer.len().saturating_sub(TAIL)..].to_vec() }
    }

    /// The complete lines that came since. An unfinished one waits for its end.
    pub fn fresh<'a>(&mut self, buffer: &'a [u8]) -> &'a [u8] {
        let size = self.tail.len();
        let start = if size == 0 {
            0
        } else if let Some(at) = (0..=buffer.len().saturating_sub(size)).rev().find(|&at| buffer[at..].starts_with(&self.tail)) {
            at + size
        } else {
            // More came than the buffer holds. It begins within a line.
            buffer.iter().position(|&b| b == b'\n').map_or(buffer.len(), |at| at + 1)
        };
        let Some(end) = buffer[start..].iter().rposition(|&b| b == b'\n').map(|at| start + at + 1) else {
            return &[];
        };
        self.tail = buffer[end.saturating_sub(TAIL)..end].to_vec();
        &buffer[start..end]
    }
}

/// Whether a line is about a file in this folder.
pub fn mentions(line: &[u8], folder: &[u8]) -> bool {
    !folder.is_empty() && line.windows(folder.len() + 1).any(|w| w.starts_with(folder) && w.ends_with(b"/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the kernel returns after all this was printed.
    fn ring(printed: &str) -> &[u8] {
        &printed.as_bytes()[printed.len().saturating_sub(4096)..]
    }

    fn lines(from: usize, to: usize) -> String {
        (from..to).map(|n| format!("[{n}] message\n")).collect()
    }

    #[test]
    fn new_lines_arrive_once_before_and_after_the_buffer_is_full() {
        let mut printed = lines(0, 3);
        let mut reader = Reader::new(ring(&printed));
        for n in 3..2000 {
            assert_eq!(reader.fresh(ring(&printed)), b"");
            let line = lines(n, n + 1);
            printed += &line;
            assert_eq!(reader.fresh(ring(&printed)), line.as_bytes(), "line {n}");
        }
    }

    #[test]
    fn the_first_message_of_an_empty_buffer_arrives() {
        let mut reader = Reader::new(b"");
        assert_eq!(reader.fresh(b""), b"");
        assert_eq!(reader.fresh(b"[1] a\n"), b"[1] a\n");
        assert_eq!(reader.fresh(b"[1] a\n[2] b\n"), b"[2] b\n");
    }

    #[test]
    fn an_unfinished_line_waits_for_its_end() {
        let mut reader = Reader::new(b"[1] a\n");
        assert_eq!(reader.fresh(b"[1] a\n[2] b\n[3] c"), b"[2] b\n");
        assert_eq!(reader.fresh(b"[1] a\n[2] b\n[3] c"), b"");
        assert_eq!(reader.fresh(b"[1] a\n[2] b\n[3] cd\n"), b"[3] cd\n");
    }

    #[test]
    fn a_line_about_the_log_itself_is_recognized() {
        assert!(mentions(b"[1] [exfat-commit] path=/System/logs/system.log size=5", b"/System/logs"));
        assert!(!mentions(b"[1] path=/System/logs2/a", b"/System/logs"));
        assert!(!mentions(b"[1] a message", b"/System/logs") && !mentions(b"", b"/System/logs") && !mentions(b"a/", b""));
    }

    #[test]
    fn after_a_flood_it_goes_on_with_a_complete_line() {
        let mut printed = lines(0, 10);
        let mut reader = Reader::new(ring(&printed));
        printed += &lines(10, 5000);
        let got = core::str::from_utf8(reader.fresh(ring(&printed))).unwrap();
        assert!(got.starts_with('[') && got.ends_with("[4999] message\n"));
        printed += &lines(5000, 5001);
        assert_eq!(reader.fresh(ring(&printed)), lines(5000, 5001).as_bytes());
    }
}
