// The input is a valid str. Each next call consumes a whole UTF-8 scalar.
struct Chars {
    bytes: &[u8],
    offset: usize,
}

trait StringMethods {}
impl StringMethods for str {
    fn chars(&self) -> Chars {
        Chars { bytes: self.as_bytes(), offset: 0 }
    }
}

impl Chars {
    fn next(&mut self) -> Option<char> {
        let bytes = self.bytes;
        let mut i = self.offset;
        if i >= bytes.len() { return None; }
        let first = bytes[i] as u32;
        i += 1;
        let mut value = first;
        if first >= 128 {
            let mut left = if first < 224 { 1usize } else if first < 240 { 2usize } else { 3usize };
            value = first & (63u32 >> left);
            while left != 0 {
                value = (value << 6) | ((bytes[i] as u32) & 63);
                i += 1;
                left -= 1;
            }
        }
        self.offset = i;
        Some(value as char)
    }
}
