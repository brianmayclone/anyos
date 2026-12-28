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
