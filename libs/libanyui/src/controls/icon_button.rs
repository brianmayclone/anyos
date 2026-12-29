use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};
use alloc::vec::Vec;

/// A symbol from ico.pak, its size in logical pixels
#[derive(Clone)]
pub(crate) struct Symbol {
    pub name: alloc::string::String,
    pub filled: bool,
    pub color: u32,
    pub size: u32,
}

/// A symbol from ico.pak in this size of the screen.
pub(crate) fn symbol_pixels(name: &str, filled: bool, size: u32, color: u32) -> Option<Vec<u32>> {
    let mut pixels = alloc::vec![0; (size * size) as usize];
    let drawn = size != 0 && libimage_client::iconpack_render_cached(name, filled, size, color, &mut pixels).is_ok();
    drawn.then_some(pixels)
}

/// Show the symbol, sharp at the current scale of the display.
pub(crate) fn set_symbol(control: &mut alloc::boxed::Box<dyn Control>, symbol: Symbol) {
    let size = crate::theme::scale(symbol.size);
    let Some(pixels) = symbol_pixels(&symbol.name, symbol.filled, size, symbol.color) else { return };
    if let Some(b) = crate::control::cast_mut::<IconButton>(control, ControlKind::IconButton) {
        b.set_icon_pixels(&pixels, size, size);
        b.symbol = Some(symbol);
    } else if let Some(b) = crate::control::cast_mut::<super::plain_button::PlainButton>(control, ControlKind::PlainButton) {
        b.set_icon_pixels(&pixels, size, size);
        b.symbol = Some(symbol);
    }
}

/// After a change of the scale
pub(crate) fn redraw_symbol(control: &mut alloc::boxed::Box<dyn Control>) {
    let symbol = match control.kind() {
        ControlKind::IconButton => crate::control::cast_mut::<IconButton>(control, ControlKind::IconButton)
            .and_then(|b| b.symbol.take()),
        ControlKind::PlainButton => crate::control::cast_mut::<super::plain_button::PlainButton>(control, ControlKind::PlainButton)
            .and_then(|b| b.symbol.take()),
        _ => None,
    };
    if let Some(symbol) = symbol {
        set_symbol(control, symbol);
    }
}

pub struct IconButton {
    pub(crate) text_base: TextControlBase,
    motion: crate::motion::Interaction,
    pressed: bool,
    pub(crate) flat: bool,
    /// Icon and text in the middle of a button wider than both.
    pub(crate) centered: bool,
    /// Pre-rendered ARGB icon pixels (from SVG rasterizer).
    pub(crate) icon_pixels: Vec<u32>,
    /// Which symbol of the system the pixels show, to draw it again in another size
    pub(crate) symbol: Option<Symbol>,
    pub(crate) icon_w: u32,
    pub(crate) icon_h: u32,
}

impl IconButton {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            motion: Default::default(),
            pressed: false,
            flat: false,
            centered: false,
            icon_pixels: Vec::new(),
            symbol: None,
            icon_w: 0,
            icon_h: 0,
        }
    }

    /// Horizontal padding inside the button (left and right).
    const H_PAD: i32 = 6;
    /// Gap between icon and text when both are present.
    const ICON_TEXT_GAP: i32 = 4;

    /// Set pre-rendered icon pixel data.
    ///
    /// Auto-resizes the button width when text is present to fit
    /// icon + gap + text horizontally.
    pub fn set_icon_pixels(&mut self, data: &[u32], w: u32, h: u32) {
        let expected = (w as usize) * (h as usize);
        if data.len() < expected {
            return;
        }
        self.symbol = None;
        self.icon_pixels.clear();
        self.icon_pixels.extend_from_slice(&data[..expected]);
        self.icon_w = w;
        self.icon_h = h;
        self.auto_size();
        self.text_base.base.mark_dirty();
    }

    /// Recompute button size to fit its content.
    fn auto_size(&mut self) {
        let has_icon = !self.icon_pixels.is_empty() || self.text_base.base.state > 0;
        let has_text = !self.text_base.text.is_empty();

        if has_icon && has_text {
            let iw = if !self.icon_pixels.is_empty() {
                crate::theme::unscale_u32(self.icon_w) as i32
            } else {
                16
            };
            let ih = if !self.icon_pixels.is_empty() {
                crate::theme::unscale_u32(self.icon_h) as i32
            } else {
                16
            };
            let font_size = self.text_base.text_style.font_size;
            let (tw, _) = crate::draw::text_size_at(&self.text_base.text, font_size);
            let needed_w = Self::H_PAD + iw + Self::ICON_TEXT_GAP + tw as i32 + Self::H_PAD;
            let needed_h = (ih + 8).max(self.text_base.base.h as i32);
            self.text_base.base.w = needed_w as u32;
            self.text_base.base.h = needed_h as u32;
        }
    }
}

impl Control for IconButton {
    fn recolor(&mut self, change: &crate::theme::PaletteChange) {
        change.symbol(&mut self.icon_pixels);
        if let Some(symbol) = &mut self.symbol {
            if let Some(shown) = self.icon_pixels.iter().find(|p| **p >> 24 != 0) {
                symbol.color = symbol.color & 0xFF00_0000 | shown & 0x00FF_FFFF;
            }
        }
    }

    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&crate::control::TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut crate::control::TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::IconButton
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let b = &self.text_base.base;
        self.motion
            .advance(now, b.hovered, self.pressed, b.disabled)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;

        // Calculate actual button size: if auto_size is set, measure content and fit
        let (button_w, button_h) = if b.auto_size {
            let has_icon = !self.icon_pixels.is_empty() || b.state > 0;
            let has_text = !self.text_base.text.is_empty();

            if has_icon && has_text {
                let iw = if !self.icon_pixels.is_empty() {
                    crate::theme::unscale_u32(self.icon_w) as i32
                } else {
                    16
                };
                let font_size = self.text_base.text_style.font_size;
                let (tw, _) = crate::draw::text_size_at(&self.text_base.text, font_size);
                let needed_w = Self::H_PAD + iw + Self::ICON_TEXT_GAP + tw as i32 + Self::H_PAD;
                let needed_h = if !self.icon_pixels.is_empty() {
                    (crate::theme::unscale_u32(self.icon_h) as i32 + 8).max(b.h as i32)
                } else {
                    (16 + 8).max(b.h as i32)
                };
                (needed_w as u32, needed_h as u32)
            } else {
                (b.w, b.h)
            }
        } else {
            (b.w, b.h)
        };

        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, button_w, button_h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let tc = crate::theme::colors();
        let icon_id = b.state;
        let custom = b.color;
        let disabled = b.disabled;
        let hovered = b.hovered;
        let focused = b.focused;
        let corner = h / 2; // Pill shape
        let has_icon = !self.icon_pixels.is_empty() || icon_id > 0;
        let h_pad = crate::theme::scale_i32(Self::H_PAD);
        let icon_text_gap = crate::theme::scale_i32(Self::ICON_TEXT_GAP);
        let default_icon_sz = crate::theme::scale_i32(16);

        let hover = self.motion.hover.value(hovered);
        let press = self.motion.press.value(self.pressed);
        if self.flat {
            // A custom color on a flat button marks it as active (toggled).
            if custom != 0 && !disabled {
                crate::draw::fill_rounded_rect(surface, x, y, w, h, corner, custom);
            }
            let alpha = (hover * 18 + press * 28) / 255;
            if !disabled && alpha != 0 {
                crate::draw::fill_rounded_rect(
                    surface,
                    x,
                    y,
                    w,
                    h,
                    corner,
                    crate::theme::with_alpha(tc.text, alpha),
                );
            }
            if focused && !disabled && crate::control::focus_by_keys() {
                crate::draw::draw_rounded_border(surface, x, y, w, h, corner, tc.accent);
            }
        } else {
            let palette = super::chrome::button_palette(custom, hover, press, disabled);
            super::chrome::draw_interactive(
                surface,
                x,
                y,
                w,
                h,
                crate::theme::button_corner(),
                palette,
                focused && !disabled,
            );
        }
        let has_text = !self.text_base.text.is_empty();
        let text_color = if disabled {
            tc.text_disabled
        } else if self.text_base.text_style.text_color != 0 {
            self.text_base.text_style.text_color
        } else if custom != 0 && !self.flat {
            super::chrome::contrast_text(custom)
        } else {
            tc.text
        };
        let icon_color = if disabled {
            tc.text_disabled
        } else if self.text_base.text_style.text_color != 0 {
            self.text_base.text_style.text_color
        } else if custom != 0 && !self.flat {
            super::chrome::contrast_text(custom)
        } else {
            tc.text_secondary
        };

        // Opacity for disabled state: 38% (visually greyed out)
        let icon_opacity = if disabled { 96u8 } else { 255u8 };

        if has_icon && has_text {
            // ── Horizontal layout: [pad | icon | gap | text | pad] ──
            let iw = if !self.icon_pixels.is_empty() {
                self.icon_w as i32
            } else {
                default_icon_sz
            };
            let ih = if !self.icon_pixels.is_empty() {
                self.icon_h as i32
            } else {
                default_icon_sz
            };
            let mut ix = x + h_pad;
            if self.centered {
                let style = &self.text_base.text_style;
                let size = crate::draw::scale_font(style.font_size);
                let (tw, _) = crate::draw::measure_text_ex(&self.text_base.text, style.font_id, size);
                ix = ix.max(x + (w as i32 - iw - icon_text_gap - tw as i32) / 2);
            }
            let iy = y + (h as i32 - ih) / 2;
            let tx = if b.style.trailing_icon {
                let start = ix;
                ix = x + w as i32 - iw - (start - x);
                start
            } else {
                ix + iw + icon_text_gap
            };
            let caption_width = if b.style.trailing_icon {
                (ix - icon_text_gap - tx).max(0) as u32
            } else {
                w.saturating_sub((tx - x) as u32)
            };

            if !self.icon_pixels.is_empty() {
                blit_alpha_opacity(
                    surface,
                    ix,
                    iy,
                    self.icon_w,
                    self.icon_h,
                    &self.icon_pixels,
                    icon_opacity,
                );
            } else {
                crate::icons::draw_icon(surface, ix, iy, icon_id, icon_color);
            }


            super::chrome::draw_caption(
                surface,
                &self.text_base,
                tx,
                y,
                caption_width,
                h,
                false,
                text_color,
            );
        } else if has_icon {
            // ── Icon only: centered ──
            if !self.icon_pixels.is_empty() {
                let ix = x + (w as i32 - self.icon_w as i32) / 2;
                let iy = y + (h as i32 - self.icon_h as i32) / 2;
                blit_alpha_opacity(
                    surface,
                    ix,
                    iy,
                    self.icon_w,
                    self.icon_h,
                    &self.icon_pixels,
                    icon_opacity,
                );
            } else {
                let ix = x + (w as i32 - default_icon_sz) / 2;
                let iy = y + (h as i32 - default_icon_sz) / 2;
                crate::icons::draw_icon(surface, ix, iy, icon_id, icon_color);
            }
        } else if has_text {
            super::chrome::draw_caption(surface, &self.text_base, x, y, w, h, true, text_color);
        }
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_mouse_down(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.motion.press.snap(true);
        self.pressed = true;
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.pressed = false;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        EventResponse::CLICK
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        if keycode == crate::control::KEY_SPACE || keycode == crate::control::KEY_ENTER {
            self.motion.press.snap(true);
            self.text_base.base.mark_dirty();
            EventResponse::CLICK
        } else {
            EventResponse::IGNORED
        }
    }
}

/// Blit ARGB pixels with alpha blending and an extra opacity multiplier.
///
/// `opacity` is 0–255: 255 = fully opaque, lower values dim the icon
/// (used for disabled state rendering).
pub fn blit_alpha_opacity(
    s: &crate::draw::Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    src: &[u32],
    opacity: u8,
) {
    if w == 0 || h == 0 || src.is_empty() || opacity == 0 {
        return;
    }
    let sw = s.width as i32;
    let clip_x0 = s.clip_x.max(0);
    let clip_y0 = s.clip_y.max(0);
    let clip_x1 = (s.clip_x + s.clip_w as i32).min(sw);
    let clip_y1 = (s.clip_y + s.clip_h as i32).min(s.height as i32);

    for row in 0..h as i32 {
        let py = y + row;
        if py < clip_y0 || py >= clip_y1 {
            continue;
        }
        let src_off = row as usize * w as usize;
        let x0 = x.max(clip_x0);
        let x1 = (x + w as i32).min(clip_x1);
        if x0 >= x1 {
            continue;
        }
        let dst_row = py as usize * s.width as usize;

        for px in x0..x1 {
            let si = src_off + (px - x) as usize;
            if si >= src.len() {
                break;
            }
            let pixel = src[si];
            let a = (pixel >> 24) * opacity as u32 / 255;
            if a == 0 {
                continue;
            }
            let di = dst_row + px as usize;
            if a >= 255 {
                unsafe {
                    *s.pixels.add(di) = pixel;
                }
            } else {
                let dst = unsafe { *s.pixels.add(di) };
                let inv = 255 - a;
                let da = (dst >> 24) & 0xFF;
                let sr = (pixel >> 16) & 0xFF;
                let sg = (pixel >> 8) & 0xFF;
                let sb = pixel & 0xFF;
                let dr = (dst >> 16) & 0xFF;
                let dg = (dst >> 8) & 0xFF;
                let db = dst & 0xFF;
                let dst_a = da * inv / 255;
                let out_a = a + dst_a;
                if out_a == 0 {
                    continue;
                }
                let r = (sr * a + dr * dst_a) / out_a;
                let g = (sg * a + dg * dst_a) / out_a;
                let b = (sb * a + db * dst_a) / out_a;
                unsafe {
                    *s.pixels.add(di) = (out_a << 24) | (r << 16) | (g << 8) | b;
                }
            }
        }
    }
}
