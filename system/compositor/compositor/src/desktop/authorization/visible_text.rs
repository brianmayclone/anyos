//! Text that somebody has to be able to read before agreeing to it.
use alloc::{format, string::String, vec::Vec};

/// Characters that cannot be seen, or that turn the direction of the text,
/// appear as their number. Nothing stays hidden.
pub(crate) fn visible(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let hidden = c.is_control() || (c.is_whitespace() && c != ' ') || matches!(c as u32,
            0xAD | 0x34F | 0x61C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F
            | 0x202A..=0x202E | 0x2060..=0x206F | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0
            | 0xFFF0..=0xFFFB | 0xE0000..=0xE0FFF);
        if hidden {
            out.push_str(&format!("<U+{:04X}>", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// Break anywhere, so that no line hides its end. Spaces fill lines as well,
/// so they cannot push the rest out of sight without a trace.
pub(crate) fn wrap(text: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let mut line = String::new();
        for c in part.chars() {
            line.push(c);
            if line.chars().nth(1).is_some() && !fits(&line) {
                line.pop();
                lines.push(core::mem::take(&mut line));
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}
