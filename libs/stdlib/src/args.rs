//! Lightweight Linux-style argument parser for no_std programs.
//!
//! Supports short flags (`-l`, `-a`), combined flags (`-la`),
//! flags with values (`-n 10`), positional arguments, and `--` to stop parsing.
//!
//! # Example
//! ```ignore
//! let mut buf = [0u8; 256];
//! let raw = anyos_std::process::args(&mut buf);
//! let args = anyos_std::args::parse(raw, b"nc"); // -n and -c take values
//! let path = args.first_or(".");
//! let lines = args.opt_u32(b'n', 10);
//! if args.has(b'l') { /* long format */ }
//! ```

use crate::{String, Vec};

const MAX_FLAGS: usize = 16;
/// `positional` has at least this many entries, the unused ones are empty.
const MIN_POSITIONAL: usize = 32;
const MAX_OPTS: usize = 8;

/// Parsed command-line arguments.
pub struct ParsedArgs<'a> {
    flags: [u8; MAX_FLAGS],
    flag_count: usize,
    opts: [(u8, &'a str); MAX_OPTS],
    opt_count: usize,
    /// Positional (non-flag) arguments, `pos_count` of them.
    pub positional: Vec<&'a str>,
    pub pos_count: usize,
}

impl<'a> ParsedArgs<'a> {
    /// Check if a short flag is set (e.g., `has(b'l')`).
    pub fn has(&self, flag: u8) -> bool {
        for i in 0..self.flag_count {
            if self.flags[i] == flag {
                return true;
            }
        }
        false
    }

    /// Get the value for an option flag (e.g., `opt(b'n')` -> `Some("10")`).
    pub fn opt(&self, flag: u8) -> Option<&'a str> {
        for i in 0..self.opt_count {
            if self.opts[i].0 == flag {
                return Some(self.opts[i].1);
            }
        }
        None
    }

    /// Get the first positional argument, or `default` if none.
    pub fn first_or(&self, default: &'a str) -> &'a str {
        if self.pos_count > 0 {
            self.positional[0]
        } else {
            default
        }
    }

    /// Get positional argument at `idx`, or `None`.
    pub fn pos(&self, idx: usize) -> Option<&'a str> {
        if idx < self.pos_count {
            Some(self.positional[idx])
        } else {
            None
        }
    }

    /// Parse a `u32` from an option value, or return `default`.
    pub fn opt_u32(&self, flag: u8, default: u32) -> u32 {
        match self.opt(flag) {
            Some(s) => parse_u32_str(s).unwrap_or(default),
            None => default,
        }
    }
}

impl ParsedArgs<'_> {
    /// The number of `head -5`, the short form of `-n 5`
    pub fn number(&self) -> Option<u32> {
        let digits = self.flags[..self.flag_count].iter().filter(|flag| flag.is_ascii_digit());
        digits.fold(None, |number, digit| Some(number.unwrap_or(0u32).saturating_mul(10).saturating_add((digit - b'0') as u32)))
    }
}

/// Parse a decimal string to u32.
fn parse_u32_str(s: &str) -> Option<u32> {
    let mut n: u32 = 0;
    if s.is_empty() {
        return None;
    }
    for &b in s.as_bytes() {
        if b < b'0' || b > b'9' {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(n)
}

/// The words of `raw` as `tokenize` makes them, as slices of `raw`. A word with
/// an escaped character is not in there. It is kept for the life of the
/// program, which reads its arguments once.
fn tokenize_quoted(raw: &str) -> Vec<&str> {
    let mut rest = raw;
    let mut words = Vec::new();
    for word in tokenize(raw) {
        match rest.find(word.as_str()) {
            Some(at) => {
                words.push(&rest[at..at + word.len()]);
                rest = &rest[at + word.len()..];
            }
            None => words.push(word.leak()),
        }
    }
    words
}

/// Tokenize a raw argument string respecting POSIX shell quoting.
///
/// Unlike [`parse`], this preserves long options and argument order exactly,
/// making it suitable for Cargo-like command lines.
pub fn tokenize(raw: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] == b' ' || bytes[i] == b'\t' {
            i += 1;
            continue;
        }

        let mut token: Vec<u8> = Vec::new();
        // "" is an argument too.
        let mut quoted = false;
        while i < len && bytes[i] != b' ' && bytes[i] != b'\t' {
            if bytes[i] == b'\'' {
                quoted = true;
                i += 1;
                while i < len && bytes[i] != b'\'' {
                    token.push(bytes[i]);
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            } else if bytes[i] == b'"' {
                quoted = true;
                i += 1;
                while i < len && bytes[i] != b'"' {
                    if bytes[i] == b'\\' && i + 1 < len {
                        let next = bytes[i + 1];
                        if next == b'"' || next == b'\\' {
                            token.push(next);
                            i += 2;
                            continue;
                        }
                    }
                    token.push(bytes[i]);
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
            } else if bytes[i] == b'\\' && i + 1 < len {
                i += 1;
                token.push(bytes[i]);
                i += 1;
            } else {
                token.push(bytes[i]);
                i += 1;
            }
        }
        if quoted || !token.is_empty() {
            // Cut only next to ASCII characters, so it is still valid text.
            tokens.push(String::from_utf8_lossy(&token).into_owned());
        }
    }

    tokens
}

/// A word for a command line that `tokenize` reads as the same text again.
pub fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/.,:=_-+@".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.into();
    }
    let mut out = String::from("\"");
    for c in word.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// Options and names of files for commands that change files. Quotes are
/// resolved, and an option that is not in `allowed` is an error, so nothing
/// happens by mistake. `--` ends the options.
pub fn options_and_files(raw: &str, allowed: &[u8]) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut options = Vec::new();
    let mut files = Vec::new();
    let mut ended = false;
    for word in tokenize(raw) {
        if ended || word.len() < 2 || !word.starts_with('-') {
            files.push(word);
        } else if word == "--" {
            ended = true;
        } else if word[1..].bytes().all(|option| allowed.contains(&option)) {
            options.extend(word[1..].bytes());
        } else {
            return Err(crate::format!("unknown option '{}'", word));
        }
    }
    Ok((options, files))
}

/// Parse a raw argument string into flags, options, and positional args.
///
/// Supports POSIX shell quoting: double-quoted (`"..."`) and single-quoted
/// (`'...'`) tokens are treated as single arguments even if they contain spaces.
///
/// `opts_with_values` lists flag characters that consume the next token as a value.
///
/// # Examples
/// - `parse("-la file.txt", b"")` → flags `[l, a]`, positional `["file.txt"]`
/// - `parse("-n 5 file.txt", b"n")` → opts `[(n, "5")]`, positional `["file.txt"]`
/// - `parse("-- -f", b"")` → positional `["-f"]` (no flags after `--`)
/// - `parse("\"hello world\" foo", b"")` → positional `["hello world", "foo"]`
pub fn parse<'a>(raw: &'a str, opts_with_values: &[u8]) -> ParsedArgs<'a> {
    let mut result = ParsedArgs {
        flags: [0; MAX_FLAGS],
        flag_count: 0,
        opts: [(0, ""); MAX_OPTS],
        opt_count: 0,
        positional: Vec::new(),
        pos_count: 0,
    };

    let tokens = tokenize_quoted(raw);
    let token_count = tokens.len();

    let mut i = 0;
    let mut stop_flags = false;

    while i < token_count {
        let token = tokens[i];

        if stop_flags || !token.starts_with('-') || token.len() < 2 {
            // Positional argument (or single "-" which means stdin in some tools)
            result.positional.push(token);
            result.pos_count += 1;
            i += 1;
            continue;
        }

        if token == "--" {
            stop_flags = true;
            i += 1;
            continue;
        }

        // Parse flags from this token (e.g., "-la" or "-n")
        let bytes = token.as_bytes();
        let mut j = 1; // skip the leading '-'
        while j < bytes.len() {
            let ch = bytes[j];

            if opts_with_values.contains(&ch) {
                // This flag takes a value
                if j + 1 < bytes.len() {
                    // Value is the rest of this token: e.g., "-n5"
                    if result.opt_count < MAX_OPTS {
                        let val_start = j + 1;
                        let val = core::str::from_utf8(&bytes[val_start..]).unwrap_or("");
                        result.opts[result.opt_count] = (ch, val);
                        result.opt_count += 1;
                    }
                    break; // consumed rest of token
                } else if i + 1 < token_count {
                    // Value is the next token: e.g., "-n 5"
                    if result.opt_count < MAX_OPTS {
                        result.opts[result.opt_count] = (ch, tokens[i + 1]);
                        result.opt_count += 1;
                    }
                    i += 1; // skip the value token
                    break;
                }
                // No value available — treat as a flag
                if result.flag_count < MAX_FLAGS {
                    result.flags[result.flag_count] = ch;
                    result.flag_count += 1;
                }
            } else {
                // Simple boolean flag
                if result.flag_count < MAX_FLAGS {
                    result.flags[result.flag_count] = ch;
                    result.flag_count += 1;
                }
            }
            j += 1;
        }

        i += 1;
    }

    if result.pos_count < MIN_POSITIONAL {
        result.positional.resize(MIN_POSITIONAL, "");
    }
    result
}

/// Between the parts of a start request to the sessionhost.
pub(crate) const PART_END: char = '\x1F';

/// The folder for a start request, or none if the request cannot name it.
pub(crate) fn request_folder(folder: &str) -> &str {
    if folder.contains(PART_END) { "" } else { folder }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_request_names_only_folders_it_can_separate() {
        for folder in ["/Users/anna/My files", ""] {
            assert_eq!(request_folder(folder), folder);
        }
        assert_eq!(request_folder("/a\x1F/b"), "");
        assert_eq!(request_folder("/a\x1F"), "");
    }

    #[test]
    fn no_file_of_a_long_list_is_dropped() {
        let raw = (0..500).map(|i| crate::format!("-v 'f {}'", i)).collect::<Vec<_>>().join(" ");
        let args = parse(&raw, b"");
        assert_eq!((args.pos_count, args.pos(499), args.pos(500)), (500, Some("f 499"), None));
        assert!(args.has(b'v'));
        assert_eq!(parse("-n 5 a", b"n").opt(b'n'), Some("5"));
        assert_eq!(parse("", b"").positional[3], "");
    }

    #[test]
    fn words_come_as_the_shell_sent_them() {
        let names = ["a b", "it's", "say \"hi\"", "back\\slash", "\\", "", "a", "\"", "ü \"ß\"", "a b"].map(String::from);
        let raw = crate::shell::join(&names);
        let args = parse(&raw, b"");
        assert_eq!(args.positional[..args.pos_count], names.each_ref().map(String::as_str), "{raw}");
        assert_eq!(parse("-n \"a\\\"b\" 'c d'e", b"n").opt(b'n'), Some("a\"b"));
        assert_eq!(parse("'c d'e", b"").pos(0), Some("c de"));
    }

    #[test]
    fn numbers_can_be_flags() {
        assert_eq!((parse("-5 a", b"nc").number(), parse("-f -120", b"nc").number()), (Some(5), Some(120)));
        assert_eq!((parse("-n 5", b"nc").number(), parse("a5", b"nc").number()), (None, None));
    }

    #[test]
    fn files_are_never_options() {
        let files = |raw| options_and_files(raw, b"rf").map(|(o, f)| (String::from_utf8(o).unwrap(), f.join("|")));
        assert_eq!(files("-rf 'a b' \"c \\\"d\\\\\" '' - ./-r"), Ok(("rf".into(), "a b|c \"d\\||-|./-r".into())));
        assert_eq!(files("-- -r -x"), Ok(("".into(), "-r|-x".into())));
        assert!(files("a -x").is_err());
    }
}
