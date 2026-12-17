//! Compositor-owned decoration. Rasterize trusted system icons only when
//! the bar or DPI changes. The same alpha coverage works for both themes.
use super::{drawing::fill_rounded_rect, theme::*, title_layout::Strip, window::title_bar_height};
use crate::ipc_protocol::title_actions::TitleAction;
use alloc::vec::Vec;

pub(super) struct Button {
    pub action: TitleAction,
    mask: Vec<u32>,
}

impl Button {
    pub fn new(action: TitleAction) -> Self {
        Self {
            action,
            mask: Vec::new(),
        }
    }

    pub fn paint(
        &mut self,
        pixels: &mut [u32],
        stride: u32,
        strip: &Strip,
        slot: usize,
        focused: bool,
        hover: bool,
        pressed: bool,
    ) {
        let left = strip.left + (slot - strip.first) as i32 * strip.step;
        let h = title_bar_height();
        let size = scale(18);
        let tint = color_titlebar_text() & 0x00ff_ffff;
        let enabled = self.action.is_enabled();
        if hover && enabled {
            let bg = tint | if pressed { 0x3600_0000 } else { 0x1b00_0000 };
            fill_rounded_rect(
                pixels,
                stride,
                h,
                left + scale_i32(2),
                scale_i32(3),
                strip.step as u32 - 2 * scale(2),
                h - 2 * scale(3),
                scale(5),
                bg,
            );
        }
        let x = left as u32 + (strip.step as u32 - size) / 2;
        let y = (h - size) / 2;
        if self.mask.len() != (size * size) as usize {
            self.mask = alloc::vec![0; (size * size) as usize];
            if libimage_client::iconpack_render_cached(
                self.action.icon(),
                false,
                size,
                0xffffffff,
                &mut self.mask,
            )
            .is_err()
            {
                let _ = libimage_client::iconpack_render_cached(
                    "help",
                    false,
                    size,
                    0xffffffff,
                    &mut self.mask,
                );
            }
        }
        let opacity = if !enabled {
            80
        } else if hover {
            255
        } else if focused {
            224
        } else {
            155
        };
        for (dy, row) in self.mask.chunks_exact(size as usize).enumerate() {
            let off = (y as usize + dy) * stride as usize + x as usize;
            let Some(dst) = pixels.get_mut(off..off + row.len()) else {
                break;
            };
            for (p, mask) in dst.iter_mut().zip(row) {
                let a = (mask >> 24) * opacity / 255;
                if a != 0 {
                    *p = crate::compositor::alpha_blend(tint | (a << 24), *p);
                }
            }
        }
    }
}
