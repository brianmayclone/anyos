//! Reads keys from the terminal, also those that arrive as a sequence of
//! several characters.

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Key {
    Char(u8),
    Ctrl(u8),
    Enter,
    Backspace,
    Delete,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    None,
}

pub(crate) fn key_byte(key: Key) -> u8 {
    match key {
        Key::Char(b) => b,
        _ => 0,
    }
}

pub(crate) struct InputReader {
    buf: [u8; 32],
    len: usize,
    pos: usize,
}

impl InputReader {
    pub(crate) fn new() -> Self {
        InputReader {
            buf: [0u8; 32],
            len: 0,
            pos: 0,
        }
    }

    pub(crate) fn read_key(&mut self) -> Key {
        // Refill buffer if exhausted
        if self.pos >= self.len {
            let n = anyos_std::fs::read(0, &mut self.buf);
            if n == 0 || n == u32::MAX {
                return Key::None;
            }
            self.len = n as usize;
            self.pos = 0;
        }

        let b = self.buf[self.pos];
        self.pos += 1;

        match b {
            0x1b => {
                // Escape sequence
                if self.pos < self.len {
                    let next = self.buf[self.pos];
                    if next == b'[' {
                        self.pos += 1;
                        return self.parse_csi();
                    }
                    // Bare escape
                    return Key::Escape;
                }
                // Try to read more bytes for escape sequence
                let mut esc_buf = [0u8; 8];
                let n = anyos_std::fs::read(0, &mut esc_buf);
                if n > 0 && n != u32::MAX && esc_buf[0] == b'[' {
                    // Store remaining bytes
                    let remaining = n as usize - 1;
                    if remaining > 0 {
                        for i in 0..remaining {
                            self.buf[i] = esc_buf[1 + i];
                        }
                        self.len = remaining;
                        self.pos = 0;
                    } else {
                        self.len = 0;
                        self.pos = 0;
                    }
                    return self.parse_csi();
                }
                if n > 0 && n != u32::MAX {
                    // Typed right after Escape, such as ":wq"
                    self.buf[..n as usize].copy_from_slice(&esc_buf[..n as usize]);
                    self.len = n as usize;
                    self.pos = 0;
                }
                Key::Escape
            }
            0x0a | 0x0d => Key::Enter,
            0x7f => Key::Backspace,
            0x08 => Key::Backspace,
            0x09 => Key::Char(b'\t'),
            1..=26 => {
                // Ctrl+A through Ctrl+Z
                Key::Ctrl(b + b'a' - 1)
            }
            0x20..=0x7e => Key::Char(b),
            _ => Key::None,
        }
    }

    fn parse_csi(&mut self) -> Key {
        // Read the CSI parameters
        let mut param: u32 = 0;
        let mut has_param = false;

        loop {
            let b = if self.pos < self.len {
                let c = self.buf[self.pos];
                self.pos += 1;
                c
            } else {
                // Try reading more
                let mut tmp = [0u8; 4];
                let n = anyos_std::fs::read(0, &mut tmp);
                if n > 0 && n != u32::MAX {
                    let c = tmp[0];
                    // Store remaining
                    let remaining = n as usize - 1;
                    if remaining > 0 {
                        for i in 0..remaining.min(self.buf.len()) {
                            self.buf[i] = tmp[1 + i];
                        }
                        self.len = remaining;
                        self.pos = 0;
                    }
                    c
                } else {
                    return Key::Escape;
                }
            };

            match b {
                b'A' => return Key::Up,
                b'B' => return Key::Down,
                b'C' => return Key::Right,
                b'D' => return Key::Left,
                b'H' => return Key::Home,
                b'F' => return Key::End,
                b'5' => {
                    // Page Up: \x1b[5~
                    self.consume_tilde();
                    return Key::PageUp;
                }
                b'6' => {
                    // Page Down: \x1b[6~
                    self.consume_tilde();
                    return Key::PageDown;
                }
                b'3' => {
                    // Delete: \x1b[3~
                    self.consume_tilde();
                    return Key::Delete;
                }
                b'~' => {
                    // End of parameterized sequence
                    return Key::None;
                }
                b'0'..=b'9' => {
                    param = param * 10 + (b - b'0') as u32;
                    has_param = true;
                }
                b';' => {
                    // Multi-param — consume rest until letter
                    param = 0;
                    has_param = false;
                }
                _ if b >= 0x40 => {
                    // Final byte of unknown sequence
                    return Key::None;
                }
                _ => {
                    // Keep reading
                }
            }
        }
    }

    fn consume_tilde(&mut self) {
        if self.pos < self.len && self.buf[self.pos] == b'~' {
            self.pos += 1;
        } else {
            let mut tmp = [0u8; 1];
            anyos_std::fs::read(0, &mut tmp);
        }
    }
}
