//! Notification cards with a shared antialiased edge and measured text.
use crate::{framebuffer::Framebuffer, Notification};
use alloc::string::String;
use anyos_std::ui::window::font_measure;
use libanyui_client::dpi;

pub const BANNER_W: u32 = 340;
pub const BANNER_H: u32 = 86;
pub const BANNER_RADIUS: u32 = 17;
/// Side of the icon of a program.
pub const ICON: u32 = 32;
pub const STACK_GAP: u32 = 8;
pub const MARGIN_TOP: u32 = 8;
pub const MARGIN_RIGHT: u32 = 12;
pub const MAX_VISIBLE: usize = 4;

/// Left edge of the close sign in the upper right corner.
const CLOSE_X: i32 = BANNER_W as i32 - 29;

/// Whether a click there means the close sign and not the banner itself.
/// The area is larger than the sign, so that it is easy to hit.
pub fn on_close(x: i32, y: i32) -> bool {
    x >= CLOSE_X - 11 && y < 42
}

fn fit(text: &str, font: u16, size: u16, width: u32, last: bool) -> (String, &str) {
    let line = text.split('\n').next().unwrap_or("");
    if font_measure(font, size, line).0 <= width && (!last || line == text) {
        return (String::from(line), text[line.len()..].trim_start());
    }
    let suffix = if last { "…" } else { "" };
    let available = width.saturating_sub(font_measure(font, size, suffix).0);
    let mut end = 0;
    for (i, c) in line.char_indices() {
        let next = i + c.len_utf8();
        if font_measure(font, size, &line[..next]).0 > available {
            break;
        }
        end = next;
    }
    if !last {
        if let Some(space) = line[..end].rfind(' ').filter(|&i| i > 0) {
            end = space;
        }
    }
    let mut out = String::from(line[..end].trim_end());
    out.push_str(suffix);
    (out, text[end..].trim_start())
}

/// Draws the banner with every pixel of the display, `fb` has that size.
pub fn render_banner(fb: &mut Framebuffer, n: &Notification, light: bool, glass: bool, scale: u32) {
    let px = |value: i32| dpi::edge(value, scale);
    let font = |size: u32| dpi::scale_size(size, scale) as u16;
    let (base, border, title, body, muted) = if light {
        (0x00f5f6fb, 0xbcffffff, 0xff161821, 0xff343844, 0xff646878)
    } else {
        (0x00252832, 0xc4616470, 0xfffafaff, 0xffe2e4ed, 0xffb5b9c9)
    };
    let tint = if glass { 0xa8000000 } else { 0xd6000000 };
    crate::panel::paint(
        &mut fb.pixels,
        fb.width,
        fb.height,
        dpi::scale_size(BANNER_RADIUS, scale),
        base | tint,
        border,
    );
    // Without any icon the initial stands there rather than an empty column.
    let x = 58;
    let width = dpi::scale_size(BANNER_W - x as u32 - 18, scale);
    let heading = core::str::from_utf8(&n.title[..n.title_len]).unwrap_or("");
    let message = core::str::from_utf8(&n.msg[..n.msg_len])
        .unwrap_or("")
        .trim();
    let side = dpi::scale_size(ICON, scale);
    if let Some(program) = &n.program {
        fb.blit_icon(program, px(14), px(27), side);
    } else {
        let color = if light { 0xff256acc } else { 0xff396fd2 };
        let fill = if n.icon.is_some() { border } else { color };
        let mut tile = alloc::vec![0; (side * side) as usize];
        crate::panel::paint(&mut tile, side, side, dpi::scale_size(10, scale), fill, fill);
        fb.blit_icon(&tile, px(14), px(27), side);
    }
    if let Some(icon) = &n.icon {
        fb.blit_icon(icon, px(22), px(35), dpi::scale_size(16, scale));
    } else if n.program.is_none() {
        let initial: String = heading
            .trim()
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        let tw = font_measure(1, font(16), &initial).0;
        if tw <= dpi::scale_size(30, scale) {
            fb.draw_text(
                1,
                font(16),
                px(30) - tw as i32 / 2,
                px(27) + anyos_std::ui::window::font_caption_y(side, 1, font(16)),
                0xffffffff,
                &initial,
            );
        }
    }
    let (caption, _) = fit(heading, 1, font(14), width - dpi::scale_size(24, scale), true);
    let (first, rest) = fit(message, 0, font(13), width, false);
    let top = if message.is_empty() {
        34
    } else if rest.is_empty() {
        22
    } else {
        13
    };
    fb.draw_text(1, font(14), px(x), px(top), title, &caption);
    fb.draw_text(0, font(17), px(CLOSE_X), px(11), muted, "×");
    fb.draw_text(0, font(13), px(x), px(top + 22), body, &first);
    if !rest.is_empty() {
        let (second, _) = fit(rest, 0, font(13), width, true);
        fb.draw_text(0, font(13), px(x), px(top + 40), body, &second);
    }
}
