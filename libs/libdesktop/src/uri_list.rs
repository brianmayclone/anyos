//! Local file URIs exchanged through the desktop clipboard.
//! A transfer holds absolute UTF-8 paths, each terminated by one NUL.
const HEX: &[u8; 16] = b"0123456789ABCDEF";

fn literal(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"-._~/".contains(&b)
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn valid(path: &[u8]) -> bool {
    path.starts_with(b"/")
        && core::str::from_utf8(path).is_ok()
        && path[1..].split(|&b| b == b'/').all(|part| {
            !part.is_empty()
                && part != b"."
                && part != b".."
                && !part.iter().any(|&b| b.is_ascii_control() || b == b'\\')
        })
}

pub fn encode(paths: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut dst = out.iter_mut();
    for path in paths.strip_suffix(&[0])?.split(|&b| b == 0) {
        if !valid(path) {
            return None;
        }
        for &b in b"file://" {
            *dst.next()? = b;
        }
        for &b in path {
            if literal(b) {
                *dst.next()? = b;
            } else {
                *dst.next()? = b'%';
                *dst.next()? = HEX[(b >> 4) as usize];
                *dst.next()? = HEX[(b & 15) as usize];
            }
        }
        *dst.next()? = b'\r';
        *dst.next()? = b'\n';
    }
    let left = dst.len();
    Some(out.len() - left)
}

pub fn decode(list: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut used = 0;
    for line in list.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        let start = used;
        let mut src = line.strip_prefix(b"file://")?.iter().copied();
        while let Some(b) = src.next() {
            *out.get_mut(used)? = if b == b'%' {
                let value = hex(src.next()?)? * 16 + hex(src.next()?)?;
                if value == b'/' {
                    return None;
                }
                value
            } else if literal(b) {
                b
            } else {
                return None;
            };
            used += 1;
        }
        if !valid(&out[start..used]) {
            return None;
        }
        *out.get_mut(used)? = 0;
        used += 1;
    }
    (used != 0).then_some(used)
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::format;
    use super::*;
    #[test]
    fn exact_size_and_one_byte_short() {
        let paths = "/a b\0/grün#%\0".as_bytes();
        let list = b"file:///a%20b\r\nfile:///gr%C3%BCn%23%25\r\n";
        let mut buf = [0; 128];
        assert_eq!(encode(paths, &mut buf[..list.len() - 1]), None);
        assert_eq!(encode(paths, &mut buf[..list.len()]), Some(list.len()));
        assert_eq!(&buf[..list.len()], list);
        assert_eq!(decode(list, &mut buf[..paths.len() - 1]), None);
        assert_eq!(decode(list, &mut buf[..paths.len()]), Some(paths.len()));
        assert_eq!(&buf[..paths.len()], paths);
    }

    #[test]
    fn no_partial_lists_or_changed_components() {
        for bad in [
            "file://other/x",
            "file:////x",
            "https://x",
            "file:///x%2fy",
            "file:///x%00",
            "file:///%2E%2e/x",
            "file:///x%5Cz",
            "file:///x?y",
            "file:///x#y",
            "file:///x%fe",
            "file:///x%0",
        ] {
            let list = format!("file:///ok\r\n{bad}\r\n");
            assert_eq!(decode(list.as_bytes(), &mut [0; 128]), None, "{bad}");
        }
        assert_eq!(encode(b"/one\0/two", &mut [0; 128]), None);
        assert_eq!(decode(b"#comment\r\nfile:///ok", &mut [0; 4]), Some(4));
    }
}
