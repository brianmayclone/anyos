//! Keys of a terminal: the byte sequences a terminal sends and the key codes
//! programs use, in both directions.

#[cfg(not(feature = "host"))]
use crate::{fs, ipc, process, Vec};

/// Prefix of the arrow keys.
/// The low byte encodes: A=Up, B=Down, C=Right, D=Left (VT100 CSI convention).
pub const KEY_ARROW_PREFIX: u32 = 0x10_0000;
/// Prefix of the navigation keys (Home/End/PageUp/PageDown/Delete).
pub const KEY_NAV_PREFIX: u32 = 0x20_0000;
/// Prefix of the function keys F1–F12. Low byte: 1=F1 … 12=F12.
pub const KEY_FN_PREFIX: u32 = 0x30_0000;

pub const KEY_UP: u32 = KEY_ARROW_PREFIX | 0x41;
pub const KEY_DOWN: u32 = KEY_ARROW_PREFIX | 0x42;
pub const KEY_RIGHT: u32 = KEY_ARROW_PREFIX | 0x43;
pub const KEY_LEFT: u32 = KEY_ARROW_PREFIX | 0x44;

/// Shift modifier bits of the arrow keys.
pub const KEY_SHIFT_BIT: u32 = 0x1400_0000;
pub const KEY_SHIFT_UP: u32 = KEY_SHIFT_BIT | 0x41;
pub const KEY_SHIFT_DOWN: u32 = KEY_SHIFT_BIT | 0x42;
pub const KEY_SHIFT_RIGHT: u32 = KEY_SHIFT_BIT | 0x43;
pub const KEY_SHIFT_LEFT: u32 = KEY_SHIFT_BIT | 0x44;

pub const KEY_HOME: u32 = KEY_NAV_PREFIX | 0x48;
pub const KEY_END: u32 = KEY_NAV_PREFIX | 0x4B;
pub const KEY_PGUP: u32 = KEY_NAV_PREFIX | 0x49;
pub const KEY_PGDOWN: u32 = KEY_NAV_PREFIX | 0x51;
pub const KEY_DELETE: u32 = KEY_NAV_PREFIX | 0x53;

pub const KEY_F1: u32 = KEY_FN_PREFIX | 0x01;
pub const KEY_F2: u32 = KEY_FN_PREFIX | 0x02;
pub const KEY_F3: u32 = KEY_FN_PREFIX | 0x03;
pub const KEY_F4: u32 = KEY_FN_PREFIX | 0x04;
pub const KEY_F5: u32 = KEY_FN_PREFIX | 0x05;
pub const KEY_F6: u32 = KEY_FN_PREFIX | 0x06;
pub const KEY_F7: u32 = KEY_FN_PREFIX | 0x07;
pub const KEY_F8: u32 = KEY_FN_PREFIX | 0x08;
pub const KEY_F9: u32 = KEY_FN_PREFIX | 0x09;
pub const KEY_F10: u32 = KEY_FN_PREFIX | 0x0A;
pub const KEY_F11: u32 = KEY_FN_PREFIX | 0x0B;
pub const KEY_F12: u32 = KEY_FN_PREFIX | 0x0C;

/// Sequences of the special keys, without the leading ESC.
const SEQUENCES: [(u32, &[u8]); 25] = [
    (KEY_UP, b"[A"),
    (KEY_DOWN, b"[B"),
    (KEY_RIGHT, b"[C"),
    (KEY_LEFT, b"[D"),
    (KEY_SHIFT_UP, b"[1;2A"),
    (KEY_SHIFT_DOWN, b"[1;2B"),
    (KEY_SHIFT_RIGHT, b"[1;2C"),
    (KEY_SHIFT_LEFT, b"[1;2D"),
    (KEY_HOME, b"[H"),
    (KEY_END, b"[F"),
    (KEY_PGUP, b"[5~"),
    (KEY_PGDOWN, b"[6~"),
    (KEY_DELETE, b"[3~"),
    (KEY_F1, b"OP"),
    (KEY_F2, b"OQ"),
    (KEY_F3, b"OR"),
    (KEY_F4, b"OS"),
    (KEY_F5, b"[15~"),
    (KEY_F6, b"[17~"),
    (KEY_F7, b"[18~"),
    (KEY_F8, b"[19~"),
    (KEY_F9, b"[20~"),
    (KEY_F10, b"[21~"),
    (KEY_F11, b"[23~"),
    (KEY_F12, b"[24~"),
];

/// What a terminal sends for `key`: a character or one of the `KEY_` codes.
/// Empty for a key without a sequence.
pub fn encode(key: u32, buf: &mut [u8; 8]) -> &[u8] {
    if let Some((_, rest)) = SEQUENCES.iter().find(|entry| entry.0 == key) {
        buf[0] = 0x1b;
        buf[1..=rest.len()].copy_from_slice(rest);
        return &buf[..=rest.len()];
    }
    // The codes of other special keys are no characters used on a keyboard.
    match char::from_u32(key) {
        Some(c) if key != 0 && key < KEY_ARROW_PREFIX => c.encode_utf8(buf).as_bytes(),
        _ => &[],
    }
}

/// The first key in `bytes` and its length. Enter is `\n`, Backspace 8, an
/// unknown sequence 0. `None` if the rest of the key is still missing.
pub fn decode(bytes: &[u8]) -> Option<(u32, usize)> {
    let first = *bytes.first()?;
    if first == 0x1b {
        return match bytes.get(1)? {
            b'[' | b'O' => {
                let end = bytes[2..].iter().position(|b| (0x40..0x7f).contains(b))? + 3;
                let known = SEQUENCES.iter().find(|entry| entry.1 == &bytes[1..end]);
                Some((known.map_or(0, |entry| entry.0), end))
            }
            _ => Some((0x1b, 1)),
        };
    }
    let length = match first {
        b'\r' => return Some((b'\n' as u32, 1)),
        0x7f => return Some((8, 1)),
        0xf0.. => 4,
        0xe0.. => 3,
        0xc0.. => 2,
        _ => 1,
    };
    let text = core::str::from_utf8(bytes.get(..length)?).ok();
    Some(match text.and_then(|text| text.chars().next()) {
        Some(c) => (c as u32, length),
        None => (0, 1),
    })
}

/// Reads single keys from the terminal of this program, without echo. The
/// terminal is as before when this ends or the program ends.
#[cfg(not(feature = "host"))]
pub struct Keys {
    waiting: Vec<u8>,
}

#[cfg(not(feature = "host"))]
impl Keys {
    pub fn new() -> Self {
        let keys = Self { waiting: Vec::new() };
        keys.resume();
        keys
    }

    /// Gives the terminal to another program until [`Keys::resume`].
    pub fn pause(&self) {
        ipc::terminal_keys(false);
        fs::set_fd_nonblock(0, false);
    }

    pub fn resume(&self) {
        ipc::terminal_keys(true);
        fs::set_fd_nonblock(0, true);
    }

    /// The next key, 0 if none was pressed. Ctrl+D (4) if the input ended.
    pub fn poll(&mut self) -> u32 {
        let mut waited = false;
        loop {
            while let Some((key, length)) = decode(&self.waiting) {
                self.waiting.drain(..length);
                if key != 0 {
                    return key;
                }
            }
            let mut buf = [0u8; 64];
            match fs::read_nonblock(0, &mut buf) {
                n @ 1.. => self.waiting.extend_from_slice(&buf[..n as usize]),
                -11 if self.waiting.is_empty() => return 0,
                -11 if !waited => {
                    // The Escape key, or the rest is still on its way.
                    process::sleep(20);
                    waited = true;
                }
                -11 => {
                    if self.waiting.remove(0) == 0x1b {
                        return 0x1b;
                    }
                }
                _ => return 4,
            }
        }
    }

    /// Waits for a key.
    pub fn wait(&mut self) -> u32 {
        loop {
            match self.poll() {
                0 => process::sleep(10),
                key => return key,
            }
        }
    }
}

#[cfg(not(feature = "host"))]
impl Drop for Keys {
    fn drop(&mut self) {
        self.pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_there_and_back() {
        for key in SEQUENCES.iter().map(|entry| entry.0).chain([3, 9, 'a' as u32, 'ä' as u32, '€' as u32]) {
            let mut buf = [0; 8];
            let bytes = encode(key, &mut buf);
            assert_eq!(decode(bytes), Some((key, bytes.len())));
            if bytes.len() > 1 {
                assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
            }
        }
        assert!(encode(0x2000_0031, &mut [0; 8]).is_empty());
        assert_eq!(decode(b"\r"), Some((10, 1)));
        assert_eq!(decode(b"\x7f"), Some((8, 1)));
        assert_eq!(decode(b"\x1b[99~x"), Some((0, 5)));
        assert_eq!(decode(b"\xffx"), None);
        assert_eq!(decode(b"\xff123"), Some((0, 1)));
    }
}
