//! What the approval surface is drawn with: sizes at 100 %, text, areas and the
//! pictures of the programs that the kernel knows.
use super::super::theme::{FONT_ID, FONT_ID_BOLD};
use crate::compositor::alpha_blend;
use alloc::{vec, vec::Vec};
use anyos_std::ui::window::{font_measure, font_render_buf};
use libpixel::marks;

pub(super) const ICON: u32 = 68;
const MANAGER: &[u8] = include_bytes!("../../../../../../apps/lxemanager/Icon.ico");
const STORE: &[u8] = include_bytes!("../../../../../../apps/store/Icon.ico");
const PACKAGES: &[u8] = include_bytes!("../../../../../../sysroot/System/media/icons/apps/anypkg.ico");
const TERMINAL: &[u8] = include_bytes!("../../../../../utilities/terminal/Icon.ico");
const SETTINGS: &[u8] = include_bytes!("../../../../settings/Icon.ico");
const STUDIO: &[u8] = include_bytes!("../../../../../../apps/anycode/Icon.ico");

/// Pixels of a length on the display
pub(super) fn px(length: i32, scale: u32) -> i32 {
    (length * scale as i32 + 50) / 100
}

/// Width of a text in pixels of the display
pub(super) fn width(size: i32, label: &str, scale: u32) -> i32 {
    font_measure(FONT_ID, px(size, scale) as u16, label).0 as i32
}

/// What is drawn on. Places and lengths are those at 100 %.
pub(super) struct Page<'a> {
    pub pixels: &'a mut [u32],
    pub w: u32,
    pub h: u32,
    pub scale: u32,
}

pub(super) fn text(p: &mut Page, x: i32, y: i32, size: u16, color: u32, label: &str) {
    font_render_buf(
        if size > 16 { FONT_ID_BOLD } else { FONT_ID },
        px(size as i32, p.scale) as u16,
        p.pixels,
        px(p.w as i32, p.scale) as u32,
        px(p.h as i32, p.scale) as u32,
        px(x, p.scale),
        px(y, p.scale),
        color,
        label,
    );
}

/// Cross in a circle for a failed attempt, around a point
pub(super) fn mark(p: &mut Page, cx: i32, cy: i32) {
    let scale = p.scale as i32;
    let (cx, cy, reach) = (px(cx, p.scale), px(cy, p.scale), px(marks::REACH, p.scale));
    let row = px(p.w as i32, p.scale);
    for y in -reach..=reach {
        for x in -reach..=reach {
            let hits = (0..16)
                .filter(|n| {
                    let at = |pixel: i32, part: i32| (pixel * 16 + part * 4 + 2) * 100 / scale;
                    marks::failed(at(x, n % 4), at(y, n / 4))
                })
                .count() as u32;
            let at = ((cy + y) * row + cx + x) as usize;
            p.pixels[at] = alpha_blend(hits * 255 / 16 << 24 | 0xff453a, p.pixels[at]);
        }
    }
}

pub(super) fn lock(p: &mut Page, x: i32, y: i32, fg: u32, bg: u32) {
    panel(p, x + 2, y, 10, 14, 5, fg);
    panel(p, x + 4, y + 2, 6, 11, 3, bg);
    panel(p, x, y + 7, 14, 11, 3, fg);
    panel(p, x + 6, y + 10, 2, 5, 1, bg);
}

// A 4x4 coverage mask is needed only inside the four small corner squares.
pub(super) fn panel(p: &mut Page, x: i32, y: i32, w: u32, h: u32, r: u32, color: u32) {
    // Edges at the same place stay at the same place.
    let end = |start: i32, length: u32| px(start + length as i32, p.scale);
    let (w, h) = ((end(x, w) - px(x, p.scale)) as u32, (end(y, h) - px(y, p.scale)) as u32);
    let (x, y, r) = (px(x, p.scale), px(y, p.scale), px(r as i32, p.scale) as u32);
    let r = r.min(w / 2).min(h / 2);
    let line = px(p.w as i32, p.scale) as usize;
    for j in 0..h {
        let dy = j.min(h - 1 - j);
        let offset = (j + y as u32) as usize * line + x as usize;
        let row = &mut p.pixels[offset..offset + w as usize];
        if dy >= r {
            row.fill(color);
            continue;
        }
        row[r as usize..(w - r) as usize].fill(color);
        for dx in 0..r {
            let mut count = 0;
            for a in 0..4 {
                for b in 0..4 {
                    let u = (r - dx) * 8 - 2 * a - 1;
                    let v = (r - dy) * 8 - 2 * b - 1;
                    count += u32::from(u * u + v * v <= r * r * 64);
                }
            }
            let src = (color & 0x00ffffff) | (((count * 255 + 8) / 16) << 24);
            for i in [dx as usize, (w - 1 - dx) as usize] {
                row[i] = if row[i] == 0 {
                    src
                } else {
                    alpha_blend(src, row[i])
                };
            }
        }
    }
}

pub(super) fn icon(image: u32, scale: u32) -> Vec<u32> {
    let side = px(ICON as i32, scale) as u32;
    let source = match image {
        1 | 4 => MANAGER,
        2 => STORE,
        3 => TERMINAL,
        14 => SETTINGS,
        16 => STUDIO,
        20 => PACKAGES,
        _ => return system_tile(image, scale),
    };
    let Some(info) = libimage_client::probe_ico_size(source, side) else {
        return system_tile(image, scale);
    };
    let mut pixels = vec![0; (info.width * info.height) as usize];
    let mut scratch = vec![0; info.scratch_needed as usize];
    let mut scaled = vec![0; (side * side) as usize];
    if libimage_client::decode_ico_size(source, side, &mut pixels, &mut scratch).is_ok()
        && libimage_client::scale_image(
            &pixels,
            info.width,
            info.height,
            &mut scaled,
            side,
            side,
            libimage_client::MODE_CONTAIN,
        )
    {
        scaled
    } else {
        system_tile(image, scale)
    }
}

fn system_tile(image: u32, scale: u32) -> Vec<u32> {
    let side = px(ICON as i32, scale) as usize;
    let mut pixels = vec![0; side * side];
    let tile = &mut Page { pixels: &mut pixels, w: ICON, h: ICON, scale };
    panel(
        tile,
        2,
        2,
        64,
        64,
        15,
        if image == 5 { 0xff097cdf } else { 0xff626773 },
    );
    if image == 5 {
        for x in [15, 36] {
            for y in [15, 36] {
                panel(tile, x, y, 17, 17, 1, 0xffffffff);
            }
        }
    } else {
        text(tile, 19, 17, 26, 0xffffffff, ".a");
    }
    pixels
}
