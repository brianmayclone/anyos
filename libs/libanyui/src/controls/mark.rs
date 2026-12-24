//! Marks for success, warning and failure in front of a text.
//!
//! The text itself keeps its normal colour. Every mark has a shape of its
//! own, so that it says the same without colours.

use crate::draw::Surface;

pub const SUCCESS: u32 = 1;
pub const WARNING: u32 = 2;
pub const ERROR: u32 = 3;
pub const INFO: u32 = 4;
/// For buttons that remove something.
pub const DELETE: u32 = 5;

fn symbol(mark: u32) -> Option<&'static str> {
    Some(match mark {
        SUCCESS => "circle-check",
        WARNING => "alert-triangle",
        ERROR => "circle-x",
        INFO => "info-circle",
        DELETE => "trash",
        _ => return None,
    })
}

/// The word for programs that read the interface aloud or as text.
pub fn word(mark: u32) -> Option<&'static str> {
    Some(match mark {
        SUCCESS => "success",
        WARNING => "warning",
        ERROR => "error",
        INFO => "info",
        DELETE => "delete",
        _ => return None,
    })
}

pub fn color(mark: u32) -> u32 {
    let tc = crate::theme::colors();
    match mark {
        SUCCESS => tc.success,
        WARNING => tc.warning,
        ERROR => tc.destructive,
        // Removing something is no failure.
        DELETE => tc.text,
        _ => tc.accent,
    }
}

/// Side of a mark beside text of this size, in the pixels of `font_size`.
pub fn side(font_size: u16) -> u32 {
    font_size as u32 + (font_size as u32 + 2) / 4
}

/// Room that a mark takes in front of the text, 0 without a mark.
pub fn advance(mark: u32, font_size: u16) -> u32 {
    if symbol(mark).is_none() {
        return 0;
    }
    side(font_size) + (font_size as u32 + 1) / 2
}

/// Draw a mark into a square of `side` device pixels.
pub fn draw(s: &Surface, mark: u32, x: i32, y: i32, side: u32, color: u32) {
    let Some(name) = symbol(mark) else { return };
    let pixels = crate::dialogs::symbol_at(name, color, side);
    if !pixels.is_empty() {
        crate::draw::blit_argb(s, x, y, side, side, &pixels);
    }
}

/// Draw a mark beside a line of text whose top is `line_y`.
pub fn draw_beside(s: &Surface, mark: u32, x: i32, line_y: i32, font: u16, size: u16, color: u32) {
    let side = side(size);
    // The middle of the letters is where a caption of this height has it.
    draw(s, mark, x, line_y - crate::draw::caption_y(0, side, font, size), side, color);
}
