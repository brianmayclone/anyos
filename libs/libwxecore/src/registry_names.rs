//! Names of keys and values in the paths of `registry_store`
use alloc::format;
use alloc::string::String;

/// `K` for a key or `V` for a value, then the name with everything but letters
/// and digits escaped. See component() in registry.c. It refuses to list a key
/// that has any other name in it.
pub(crate) fn part(kind: char, name: &str) -> String {
    let mut out = String::from(kind);
    for unit in name.encode_utf16() {
        match u8::try_from(unit) {
            Ok(c) if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-') => out.push(c as char),
            _ => out.push_str(&format!("~{unit:04X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::part;

    #[test]
    fn escapes_everything_but_letters_and_digits() {
        assert_eq!(part('V', "ProgramFilesDir (x86)"), "VProgramFilesDir~0020~0028x86~0029");
        assert_eq!(part('K', "W. Europe Standard Time"), "KW~002E~0020Europe~0020Standard~0020Time");
        assert_eq!(part('V', "a_b-1\u{e4}"), "Va_b-1~00E4");
    }
}
