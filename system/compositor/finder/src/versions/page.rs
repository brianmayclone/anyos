//! Page boundaries are byte offsets. A UTF-8 character crossing a boundary
//! belongs to the page on which it starts.
use alloc::string::String;
use core::fmt::Write;

pub const PAGE: u64 = 8192;

pub fn render(bytes: &[u8], first: usize, len: usize) -> String {
    let end = first + len;
    // At most three bytes of context on each side.
    for left in 0..=first {
        for right in end..=bytes.len() {
            if let Ok(text) = core::str::from_utf8(&bytes[left..right]) {
                if text.contains('\0') {
                    break;
                }
                let skip = (first - left..=text.len())
                    .find(|n| text.is_char_boundary(*n))
                    .unwrap();
                return text[skip..].into();
            }
        }
    }
    hex(&bytes[first..end])
}

pub fn hex(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for chunk in bytes.chunks(16) {
        for byte in chunk {
            let _ = write!(hex, "{byte:02X} ");
        }
        hex.push('\n');
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_crossing_page_boundary() {
        let bytes = "ab🦀éß".as_bytes();
        for split in 3..6 {
            let a = render(&bytes[..split + 3], 0, split);
            let b = render(&bytes[split - 3..], 3, bytes.len() - split);
            assert_eq!(a + &b, "ab🦀éß");
        }
    }
    #[test]
    fn hex_keeps_all_bytes_across_mixed_data() {
        let mut bytes = alloc::vec![0; PAGE as usize - 1];
        bytes.extend_from_slice("é".as_bytes());
        let (first, last) = bytes.split_at(PAGE as usize);
        assert!(hex(first).ends_with("C3 \n"));
        assert_eq!(hex(last), "A9 \n");
    }
    #[test]
    fn binary_data_only_shows_bytes_in_page() {
        assert_eq!(render(&[1, 2, 3, 0, 9, 255, 1], 3, 3), "00 09 FF \n");
        assert_eq!(render(&[], 0, 0), "");
    }
}
