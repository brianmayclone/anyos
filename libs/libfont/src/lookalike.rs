//! Stand-ins for characters that no system font has.

/// A character that looks the same as one that no system font has. Programs in
/// a terminal use these, such as Claude Code for its output and its mode.
pub(crate) fn of(ch: char) -> Option<char> {
    Some(match ch {
        '\u{23be}' => '\u{250c}', // ⎾ ┌
        '\u{23bf}' => '\u{2514}', // ⎿ └
        '\u{23cb}' => '\u{2510}', // ⏋ ┐
        '\u{23cc}' => '\u{2518}', // ⏌ ┘
        '\u{23af}' => '\u{2500}', // ⎯ ─
        '\u{23d0}' => '\u{2502}', // ⏐ │
        '\u{23b8}' => '\u{258f}', // ⎸ ▏
        '\u{23b9}' => '\u{2595}', // ⎹ ▕
        '\u{23f4}' => '\u{25c0}', // ⏴ ◀
        '\u{23f5}' => '\u{25b6}', // ⏵ ▶
        '\u{23f6}' => '\u{25b2}', // ⏶ ▲
        '\u{23f7}' => '\u{25bc}', // ⏷ ▼
        '\u{2b1d}' => '\u{25aa}', // ⬝ ▪
        '\u{2b1e}' => '\u{25ab}', // ⬞ ▫
        _ => return None,
    })
}
