// Questions about the letters of ASCII, for bytes and characters.
fn is_ascii(&self) -> bool { (*self as u32) < 128 }
fn is_ascii_digit(&self) -> bool { let c = *self as u32; c >= 48 && c <= 57 }
fn is_ascii_uppercase(&self) -> bool { let c = *self as u32; c >= 65 && c <= 90 }
fn is_ascii_lowercase(&self) -> bool { let c = *self as u32; c >= 97 && c <= 122 }
fn is_ascii_alphabetic(&self) -> bool { self.is_ascii_uppercase() || self.is_ascii_lowercase() }
fn is_ascii_alphanumeric(&self) -> bool { self.is_ascii_alphabetic() || self.is_ascii_digit() }
fn is_ascii_hexdigit(&self) -> bool {
    let c = *self as u32;
    self.is_ascii_digit() || c >= 65 && c <= 70 || c >= 97 && c <= 102
}
fn is_ascii_whitespace(&self) -> bool { let c = *self as u32; c == 32 || c == 9 || c == 10 || c == 12 || c == 13 }
fn is_ascii_graphic(&self) -> bool { let c = *self as u32; c > 32 && c < 127 }
fn is_ascii_punctuation(&self) -> bool { self.is_ascii_graphic() && !self.is_ascii_alphanumeric() }
fn is_ascii_control(&self) -> bool { let c = *self as u32; c < 32 || c == 127 }
fn to_ascii_uppercase(&self) -> Own { if self.is_ascii_lowercase() { (*self as u8 - 32) as Own } else { *self } }
fn to_ascii_lowercase(&self) -> Own { if self.is_ascii_uppercase() { (*self as u8 + 32) as Own } else { *self } }
fn eq_ignore_ascii_case(&self, other: &Own) -> bool { self.to_ascii_lowercase() == other.to_ascii_lowercase() }
