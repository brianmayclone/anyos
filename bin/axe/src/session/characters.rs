//! Android key codes of the keys that enter a character.
//!
//! Only the character counts. The number of such a key is its place on the keyboard, not a
//! character: Shift on the right has the number of a 6, Alt that of an 8.

/// The character of a key. With Ctrl held it can be a control code.
fn character(code: u32) -> Option<char> {
    match code {
        1..=26 => char::from_u32(code + 0x60),
        _ => char::from_u32(code).filter(|c| !c.is_control()),
    }
}

/// Android key code of a character on the main block.
pub fn plain(code: u32) -> Option<i32> {
    Some(match character(code)?.to_ascii_lowercase() {
        c @ 'a'..='z' => 29 + c as i32 - 'a' as i32,
        c @ '0'..='9' => 7 + c as i32 - '0' as i32,
        ' ' => 62,
        _ => return None,
    })
}

/// Android KEYCODE_V, after translating either the character or control code.
pub fn paste(code: i32, action: i32, shortcut: bool, front: bool) -> bool {
    const KEYCODE_V: i32 = 50;
    front && shortcut && action == 0 && code == KEYCODE_V
}

/// Android key code of a sign in a shortcut, such as Ctrl and plus to enlarge a page.
pub fn sign(code: u32) -> Option<i32> {
    Some(match character(code)? {
        ',' => 55,
        '.' => 56,
        '-' => 69,
        '=' => 70,
        '[' => 71,
        ']' => 72,
        '\\' => 73,
        ';' => 74,
        '/' => 76,
        '+' => 81,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{paste, plain, sign};

    #[test]
    fn only_a_focused_paste_key_down_requests_desktop_text() {
        for c in [b'v', b'V', 22] {
            let code = plain(c.into()).unwrap();
            assert!(paste(code, 0, true, true));
            assert!(!paste(code, 1, true, true));
            assert!(!paste(code, 0, false, true));
            assert!(!paste(code, 0, true, false));
        }
        for c in [b'a', b'c', b'x', b'z'] {
            assert!(!paste(plain(c.into()).unwrap(), 0, true, true));
        }
    }

    #[test]
    fn keys_of_characters() {
        assert_eq!([b'a', b'Z', b'0', b'9', b' '].map(|c| plain(c.into())), [29, 54, 7, 16, 62].map(Some));
        assert_eq!(plain(3), Some(31), "Ctrl+C as a control code");
        assert_eq!((sign('+' as u32), sign('/' as u32), sign('a' as u32)), (Some(81), Some(76), None));
    }

    #[test]
    fn a_key_without_a_character_enters_none() {
        assert_eq!((plain(0), sign(0)), (None, None));
    }
}
