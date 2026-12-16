//! Split the tail of a Win32 command line for the CRT argument arrays.
//! argv[0] comes from the independently resolved executable path.
use alloc::{string::String, vec::Vec};

pub(super) fn split(args: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut chars = args.chars().peekable();
    while chars.peek().is_some() {
        if matches!(chars.peek(), Some(' ' | '\t')) {
            chars.next();
            continue;
        }
        let mut quoted = false;
        let mut word = String::new();
        loop {
            let mut slashes = 0;
            while chars.peek() == Some(&'\\') {
                chars.next();
                slashes += 1;
            }
            if chars.peek() == Some(&'"') {
                chars.next();
                word.extend(core::iter::repeat_n('\\', slashes / 2));
                if slashes % 2 == 1 {
                    word.push('"');
                } else if quoted && chars.peek() == Some(&'"') {
                    chars.next();
                    word.push('"');
                } else {
                    quoted = !quoted;
                }
            } else {
                word.extend(core::iter::repeat_n('\\', slashes));
                match chars.next() {
                    Some(' ' | '\t') if !quoted => break,
                    Some(ch) => word.push(ch),
                    None => break,
                }
            }
        }
        result.push(word);
    }
    result
}
