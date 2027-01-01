//! Split the tail of a Win32 command line for the CRT argument arrays.
//! argv[0] comes from the independently resolved executable path.
use alloc::{string::String, vec::Vec};

/// What a new program sees as its command line.
#[derive(Clone, Copy)]
pub(crate) struct CommandLine<'a> {
    /// The part behind the name of the program.
    pub args: &'a str,
    /// The whole line as CreateProcess received it. The program gets each
    /// character of it, also spaces at the end and needless quotes. Some
    /// look for the first space and give up without one.
    pub exact: Option<&'a str>,
}

impl<'a> CommandLine<'a> {
    pub(crate) fn of(args: &'a str) -> Self {
        Self { args, exact: None }
    }

    pub(super) fn text(&self, image: &str) -> String {
        self.exact.map_or_else(|| build_windows_command_line(image, self.args), String::from)
    }
}

/// The line of a program that the user or ShellExecute starts. Like the shell
/// of Windows it puts the path in quotes and a space behind it, also without
/// arguments. Installers cut their own arguments out of it.
fn build_windows_command_line(image_path: &str, args: &str) -> String {
    alloc::format!("\"{}\" {}", image_path, args.trim())
}

/// Both command lines and the argument vectors of the CRT, laid out for
/// `base`. The vectors have their own strings: programs may tokenize the
/// buffers of GetCommandLine in place.
pub(super) struct Block {
    pub bytes: Vec<u8>,
    pub count: u32,
    pub line_a: u64,
    pub line_w: u64,
    pub argv: u64,
    pub wargv: u64,
}

impl Block {
    pub(super) fn new(base: u64, line: &str, image: &str, args: &str) -> Option<Self> {
        if line.encode_utf16().count() >= super::WXE_COMMAND_LINE_UNITS {
            return None;
        }
        let words = split(args);
        let count = words.len() + 1;
        let vector = (count + 1) * 8;
        let mut bytes = alloc::vec![0; vector * 2];
        let wide = |bytes: &mut Vec<u8>, text: &str| {
            let at = base + bytes.len() as u64;
            bytes.extend(text.encode_utf16().chain(core::iter::once(0)).flat_map(u16::to_le_bytes));
            at
        };
        // All wide strings first keeps them aligned.
        let line_w = wide(&mut bytes, line);
        for (i, word) in core::iter::once(image).chain(words.iter().map(String::as_str)).enumerate() {
            let at = wide(&mut bytes, word);
            bytes[vector + i * 8..][..8].copy_from_slice(&at.to_le_bytes());
        }
        let narrow = |bytes: &mut Vec<u8>, text: &str| {
            let at = base + bytes.len() as u64;
            bytes.extend_from_slice(text.as_bytes());
            bytes.push(0);
            at
        };
        let line_a = narrow(&mut bytes, line);
        for (i, word) in core::iter::once(image).chain(words.iter().map(String::as_str)).enumerate() {
            let at = narrow(&mut bytes, word);
            bytes[i * 8..][..8].copy_from_slice(&at.to_le_bytes());
        }
        Some(Self { bytes, count: count as u32, line_a, line_w, argv: base, wargv: base + vector as u64 })
    }
}

pub(crate) fn split(args: &str) -> Vec<String> {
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
