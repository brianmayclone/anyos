// Methods of characters only.
fn len_utf8(self) -> usize {
    let c = self as u32;
    if c < 128 { 1 } else if c < 2048 { 2 } else if c < 65536 { 3 } else { 4 }
}
fn to_digit(self, radix: u32) -> Option<u32> {
    let c = self as u32;
    let digit = if c >= 48 && c <= 57 { c - 48 } else if c >= 97 && c <= 122 { c - 87 } else if c >= 65 && c <= 90 { c - 55 } else { 36 };
    if digit < radix { Some(digit) } else { None }
}
fn is_digit(self, radix: u32) -> bool { self.to_digit(radix).is_some() }

fn encode_utf8(self, buf: &mut [u8]) -> &mut str {
    let len = self.len_utf8();
    // The injected methods run after macro expansion. Trap before writing.
    if buf.len() < len { unsafe { asm!("ud2"); } }
    let mut c = self as u32;
    let mut i = len;
    while i > 1 {
        i -= 1;
        buf[i] = (128 | (c & 63)) as u8;
        c >>= 6;
    }
    let prefix: u32 = match len { 1 => 0, 2 => 192, 3 => 224, _ => 240 };
    buf[0] = (prefix | c) as u8;
    // The initialized prefix encodes one scalar. Keep its length and exclusive borrow.
    unsafe { &mut *(&mut buf[..len] as *mut [u8] as *mut str) }
}
