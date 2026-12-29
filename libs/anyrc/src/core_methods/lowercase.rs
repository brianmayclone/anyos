// One past the largest Unicode scalar marks an empty slot. NUL is a character.
struct ToLowercase {
    first: u32,
    second: u32,
}

impl ToLowercase {
    fn next(&mut self) -> Option<char> {
        if self.first == 1114112 { return None; }
        let c = self.first as char;
        self.first = self.second;
        self.second = 1114112;
        Some(c)
    }
}
