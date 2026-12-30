//! Lines that LXE adds to settings which others may have changed.
use alloc::vec::Vec;

/// Everything up to the end, or nothing after an error.
pub(crate) fn read_all(mut read: impl FnMut(&mut [u8]) -> Option<usize>) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        match read(&mut buf)? {
            0 => return Some(data),
            n => data.extend_from_slice(&buf[..n]),
        }
    }
}

/// The new content, or nothing if a line already begins with `key`. The file
/// can have characters of any encoding.
pub(crate) fn with(mut body: Vec<u8>, key: &str, lines: &str) -> Option<Vec<u8>> {
    if body.split(|&c| c == b'\n').any(|line| line.starts_with(key.as_bytes())) {
        return None;
    }
    if !body.is_empty() && !body.ends_with(b"\n") {
        body.push(b'\n');
    }
    body.extend_from_slice(lines.as_bytes());
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_after_the_first_part_gives_nothing() {
        let mut parts = 0;
        assert_eq!(read_all(|_| { parts += 1; (parts == 1).then_some(512) }), None);
        let mut left = 1000;
        let all = read_all(|buf| { let n = left.min(buf.len()); buf[..n].fill(b'a'); left -= n; Some(n) });
        assert_eq!(all, Some(vec![b'a'; 1000]));
    }

    #[test]
    fn other_lines_stay_in_any_encoding() {
        let own = b"# gr\xfc\xdfe\nalias a=b".to_vec();
        assert_eq!(with(own.clone(), "# key", "# key\nx\n").unwrap(), b"# gr\xfc\xdfe\nalias a=b\n# key\nx\n");
        assert_eq!(with(Vec::new(), "# key", "# key\n").unwrap(), b"# key\n");
        assert_eq!(with([&own[..], b"\n# key of ours\n"].concat(), "# key", "# key\n"), None);
    }
}
