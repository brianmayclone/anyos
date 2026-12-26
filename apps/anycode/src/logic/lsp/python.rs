//! Where the checker of Python sees a problem.
use super::*;

/// The checker gives the beginning in bytes, while the rest of the server
/// counts characters, and it always ends at the end of the line. A name that
/// the message quotes is all that has to be marked. None for other problems,
/// such as a text that is no Python at all.
pub(super) fn place(line: &str, start: u32, end: u32, message: &str) -> Option<(u32, u32)> {
    let long = line.chars().count() as u32;
    let start = start as usize;
    if end < long || end > long + 1 || !line.is_char_boundary(start) {
        return None;
    }
    let name = message.split('\'').nth(1).filter(|n| !n.is_empty() && line[start..].starts_with(n));
    Some((start as u32, name.map_or(line.len(), |n| start + n.len()) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_behind_wide_characters_is_marked() {
        let line = "text = \"Grüße 😀\"; other = wrong + 1";
        let start = line.find("wrong").unwrap() as u32;
        let end = line.chars().count() as u32 + 1;
        assert_eq!(place(line, start, end, "undefined name 'wrong'"), Some((start, start + 5)));
        assert_eq!(place(line, 0, end, "'os' imported but unused"), Some((0, line.len() as u32)));
        assert_eq!(place(line, 3, 90, "invalid syntax"), None);
        assert_eq!(place("ü", 1, 2, "x"), None);
    }
}
