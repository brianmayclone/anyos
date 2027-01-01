// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
use crate::draw::Surface;

#[derive(Clone, Copy)]
pub struct Palette {
    pub border: u32,
    pub fill: u32,
    pub focus_ring: u32,
    pub focus_glow: u32,
}

pub fn blend(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(255);
    let inv = 255 - t;
    let aa = (a >> 24) & 0xFF;
    let ar = (a >> 16) & 0xFF;
    let ag = (a >> 8) & 0xFF;
    let ab = a & 0xFF;
    let ba = (b >> 24) & 0xFF;
    let br = (b >> 16) & 0xFF;
    let bg = (b >> 8) & 0xFF;
    let bb = b & 0xFF;
    let oa = (aa * inv + ba * t) / 255;
    let or = (ar * inv + br * t) / 255;
    let og = (ag * inv + bg * t) / 255;
    let ob = (ab * inv + bb * t) / 255;
    (oa << 24) | (or << 16) | (og << 8) | ob
}

pub fn neutral_palette(hovered: bool, pressed: bool, disabled: bool) -> Palette {
    button_palette(0, hovered as u32 * 255, pressed as u32 * 255, disabled)
}

pub fn accent_palette(base: u32, hovered: bool, pressed: bool, disabled: bool) -> Palette {
    button_palette(base, hovered as u32 * 255, pressed as u32 * 255, disabled)
}

/// Use theme colors for the entire interaction, including light themes
/// where hover should darken a neutral button.
pub fn button_palette(custom: u32, hover: u32, press: u32, disabled: bool) -> Palette {
    let tc = crate::theme::colors();
    let (normal, over, down) = if custom == 0 {
        (tc.control_bg, tc.control_hover, tc.control_pressed)
    } else {
        let over = if custom == tc.accent {
            tc.accent_hover
        } else {
            blend(custom, 0xFFFFFFFF, 24)
        };
        (custom, over, blend(custom, 0xFF000000, 32))
    };
    let fill = if disabled {
        blend(normal, tc.window_bg, 148)
    } else {
        blend(blend(normal, over, hover), down, press)
    };
    Palette {
        border: blend(
            fill,
            if custom == 0 { tc.text } else { 0xFF000000 },
            if disabled { 12 } else { 31 },
        ),
        fill,
        focus_ring: tc.accent,
        focus_glow: crate::theme::with_alpha(tc.accent_hover, 80),
    }
}

/// Prefer dark ink on bright custom colors and light ink on dark colors.
pub fn contrast_text(background: u32) -> u32 {
    let brightness = ((background >> 16) & 255) * 299
        + ((background >> 8) & 255) * 587
        + (background & 255) * 114;
    if brightness >= 152000 {
        0xFF101722
    } else {
        0xFFFFFFFF
    }
}

/// Keep focus visible inside the control's dirty rect. The original surface
/// fill could completely cover an outline painted before it.
pub fn draw_interactive(
    s: &Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    r: u32,
    mut palette: Palette,
    focus: bool,
) {
    // On an accent button the ring lies inside the edge. A light ring at the
    // edge itself would disappear on a light window.
    let inside = focus && palette.fill == palette.focus_ring;
    if focus && !inside {
        palette.border = palette.focus_ring;
    }
    let thickness = if focus && !inside { 2 } else { 1 };
    surface_layers(s, x, y, w, h, r, palette, crate::theme::scale(thickness));
    let gap = crate::theme::scale(2);
    if inside && w > 4 * gap && h > 4 * gap {
        let ring = contrast_text(palette.fill);
        for step in 0..crate::theme::scale(1) {
            let d = gap + step;
            crate::draw::draw_rounded_border(
                s, x + d as i32, y + d as i32, w - 2 * d, h - 2 * d, r.saturating_sub(d), ring,
            );
        }
    }
}

/// The hint in an empty field ends with an ellipsis if it does not fit.
pub fn draw_placeholder(s: &Surface, x: i32, y: i32, color: u32, text: &[u8], size: u16, width: u32) {
    let measure = |t: &str| crate::draw::measure_text_ex(t.as_bytes(), 0, size).0;
    if let Ok(line) = core::str::from_utf8(text) {
        if measure(line) > width + 2 {
            let short = crate::dialogs::layout::shorten(line, width, measure);
            return crate::draw::draw_text_sized(s, x, y, color, short.as_bytes(), size);
        }
    }
    crate::draw::draw_text_sized(s, x, y, color, text, size);
}

/// Draw the cue in the same clipped coordinates as the rendered glyph.
/// Ignore stale offsets when a caller changes a caption or a line wraps.
pub fn draw_mnemonic(
    s: &Surface, text: &crate::control::TextControlBase, line: &[u8], start: usize,
    x: i32, y: i32, ink: u32, size: u16,
) {
    let Some(pos) = (text.base.style.mnemonic as usize).checked_sub(start + 1) else { return };
    let Some(suffix) = line.get(pos..) else { return };
    let Some(ch) = core::str::from_utf8(suffix).ok().and_then(|t| t.chars().next()) else { return };
    let id = text.text_style.font_id;
    let left = crate::draw::measure_text_ex(&line[..pos], id, size).0 as i32;
    let (width, height) = crate::draw::measure_text_ex(&suffix[..ch.len_utf8()], id, size);
    let thickness = (size as u32 / 16).max(1);
    let offset = height.saturating_sub((size as u32 / 6).max(thickness));
    crate::draw::fill_rect(s, x + left, y + offset as i32, width, thickness, ink);
}

pub(super) fn caption_ink(text: &crate::control::TextControlBase, default_color: u32) -> u32 {
    let tc = crate::theme::colors();
    if text.base.disabled {
        blend(tc.text_disabled, tc.text, 80)
    } else if text.text_style.text_color != 0 {
        text.text_style.text_color
    } else {
        default_color
    }
}

pub fn draw_caption(
    s: &Surface,
    text: &crate::control::TextControlBase,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    centered: bool,
    default_color: u32,
) {
    if text.text.is_empty() || w == 0 || h == 0 {
        return;
    }
    let style = text.text_style;
    let size = crate::draw::scale_font(style.font_size);
    let (tw, _) = crate::draw::measure_text_ex(&text.text, style.font_id, size);
    let mark = text.base.style.mark;
    let lead = super::mark::advance(mark, size);
    let mark_x = if centered {
        x + w.saturating_sub(tw + lead) as i32 / 2
    } else {
        x
    };
    let tx = mark_x + lead as i32;
    let ty = crate::draw::caption_y(y, h, style.font_id, size);
    let ink = caption_ink(text, default_color);
    let clip = s.with_clip(x, y, w, h);
    if lead != 0 {
        // On a coloured button the mark has the colour of the text.
        let color = if text.base.disabled || text.base.color != 0 { ink } else { super::mark::color(mark) };
        super::mark::draw_beside(&clip, mark, mark_x, ty, style.font_id, size, color);
    }
    crate::draw::draw_text_ex(
        &clip,
        tx,
        ty,
        ink,
        &text.text,
        style.font_id,
        size,
    );
    draw_mnemonic(&clip, text, &text.text, 0, tx, ty, ink, size);
}

pub fn field_palette(custom: u32, hovered: bool, focused: bool, disabled: bool) -> Palette {
    let tc = crate::theme::colors();
    let base = if custom != 0 { custom } else { tc.input_bg };
    let fill = if disabled {
        crate::theme::darken(base, 8)
    } else if hovered {
        crate::theme::lighten(base, 4)
    } else {
        base
    };
    Palette {
        border: if focused {
            tc.input_focus
        } else if hovered && !disabled {
            blend(tc.input_border, tc.accent, 110)
        } else {
            tc.input_border
        },
        fill,
        focus_ring: tc.accent,
        focus_glow: if focused && !disabled {
            crate::theme::with_alpha(tc.accent_hover, 88)
        } else {
            0
        },
    }
}

pub fn flat_field_palette(custom: u32, hovered: bool, focused: bool, disabled: bool) -> Palette {
    let tc = crate::theme::colors();
    let base = if custom != 0 { custom } else { tc.input_bg };
    let fill = if disabled {
        crate::theme::darken(base, 6)
    } else if hovered {
        blend(base, tc.control_hover, 28)
    } else {
        base
    };
    Palette {
        border: if focused {
            tc.input_focus
        } else if hovered && !disabled {
            blend(tc.input_border, tc.accent, 72)
        } else {
            tc.input_border
        },
        fill,
        focus_ring: tc.accent,
        focus_glow: if focused && !disabled {
            crate::theme::with_alpha(tc.accent_hover, 88)
        } else {
            0
        },
    }
}

/// Border and fill of a floating panel such as an alert.
pub fn card_palette() -> Palette {
    let tc = crate::theme::colors();
    Palette {
        border: tc.card_border,
        fill: tc.card_bg,
        focus_ring: tc.accent,
        focus_glow: crate::theme::with_alpha(tc.accent_hover, 90),
    }
}

pub fn draw_focus(
    surface: &Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    corner: u32,
    palette: Palette,
) {
    if w <= 4 || h <= 4 {
        return;
    }

    if palette.focus_glow >> 24 != 0 {
        crate::draw::fill_rounded_rect(
            surface,
            x + 1,
            y + 1,
            w.saturating_sub(2),
            h.saturating_sub(2),
            corner.saturating_sub(1),
            palette.focus_glow,
        );
    }

    crate::draw::draw_rounded_border(surface, x, y, w, h, corner, palette.focus_ring);
    if w > 4 && h > 4 {
        crate::draw::draw_rounded_border(
            surface,
            x + 1,
            y + 1,
            w.saturating_sub(2),
            h.saturating_sub(2),
            corner.saturating_sub(1),
            crate::theme::with_alpha(palette.focus_ring, 120),
        );
    }
}

pub fn draw_surface(
    surface: &Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    corner: u32,
    palette: Palette,
) {
    surface_layers(surface, x, y, w, h, corner, palette, crate::theme::scale(1));
}

// Two clipped antialiased passes replace five narrow gloss bands and two
// hairlines. Both passes stay on librender's shared raster path.
fn surface_layers(
    surface: &Surface,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    corner: u32,
    palette: Palette,
    inset: u32,
) {
    let r = corner.min(w.min(h) / 2);
    crate::draw::fill_rounded_rect(surface, x, y, w, h, r, palette.border);
    if w <= inset * 2 || h <= inset * 2 {
        return;
    }
    crate::draw::fill_rounded_rect(
        surface,
        x + inset as i32,
        y + inset as i32,
        w - inset * 2,
        h - inset * 2,
        r.saturating_sub(inset),
        palette.fill,
    );
}

/// A group is a quiet surface, told apart by its fill alone. The faint edge
/// only keeps a card visible that lies on another card.
pub fn draw_card(surface: &Surface, x: i32, y: i32, w: u32, h: u32, corner: u32) {
    let tc = crate::theme::colors();
    let palette = Palette {
        border: blend(tc.card_bg, tc.text, if crate::theme::is_light() { 14 } else { 8 }),
        ..card_palette()
    };
    draw_surface(surface, x, y, w, h, corner, palette);
}

/// The same surface in a color of its own, for a card that lies on a
/// background outside of the theme.
pub fn draw_colored_card(surface: &Surface, x: i32, y: i32, w: u32, h: u32, corner: u32, fill: u32) {
    let green = (fill >> 8) & 0xff; // close enough to the brightness
    let edge = if green >= 128 { 0xff00_0000 } else { 0xffff_ffff };
    let palette = Palette { fill, border: blend(fill, edge, 28), ..card_palette() };
    draw_surface(surface, x, y, w, h, corner, palette);
}

pub fn fit_choice_caption(text: &mut crate::control::TextControlBase) {
    if text.base.w == 20 && !text.text.is_empty() {
        let style = text.text_style;
        let (width, _) = crate::draw::measure_text_ex(&text.text, style.font_id, style.font_size);
        text.base.w = width.saturating_add(28);
    }
}

pub fn draw_choice(
    surface: &Surface,
    text: &crate::control::TextControlBase,
    ctx: crate::control::RenderContext,
    amount: u32,
    radio: bool,
) {
    let tc = crate::theme::colors();
    let size = if radio {
        crate::theme::radio_size()
    } else {
        crate::theme::checkbox_size()
    };
    // A control that is too narrow for its text gets a smaller mark closer to
    // the text. Dialogs of other systems leave less room for it.
    let style = text.text_style;
    let font = crate::draw::scale_font(style.font_size);
    let (needed, _) = crate::draw::measure_text_ex(&text.text, style.font_id, font);
    let gap = crate::theme::scale(6);
    let missing = (size + gap + needed).saturating_sub(ctx.w);
    let closer = missing.min(crate::theme::scale(2));
    let gap = gap - closer;
    let size = size - (missing - closer).min(crate::theme::scale(5));
    let size = size.min(ctx.w).min(ctx.h);
    if size == 0 {
        return;
    }
    let x = ctx.x;
    let y = ctx.y + ((ctx.h - size) / 2) as i32;
    draw_mark(surface, x, y, size, amount, radio, (ctx.hovered, ctx.focused, ctx.disabled));
    let indent = size + gap;
    draw_caption(
        surface,
        text,
        x + indent as i32,
        ctx.y,
        ctx.w.saturating_sub(indent),
        ctx.h,
        false,
        tc.text,
    );
}

/// The box or circle of a choice without its text.
pub fn draw_mark(surface: &Surface, x: i32, y: i32, size: u32, amount: u32, radio: bool, (hovered, focused, disabled): (bool, bool, bool)) {
    let tc = crate::theme::colors();
    let mut palette = field_palette(0, hovered, false, disabled);
    let accent = accent_palette(tc.accent, hovered, false, disabled);
    palette.fill = blend(palette.fill, accent.fill, amount);
    palette.border = blend(palette.border, accent.border, amount);
    let corner = if radio {
        size / 2
    } else {
        crate::theme::scale(5)
    };
    draw_interactive(
        surface,
        x,
        y,
        size,
        size,
        corner,
        palette,
        focused && !disabled,
    );
    if amount > 0 && size >= 10 {
        let ink = blend(palette.fill, tc.check_mark, amount);
        if radio {
            let diameter = (size * 8 * amount + 2295) / (18 * 255);
            let inset = (size - diameter) as i32 / 2;
            crate::draw::fill_rounded_rect(
                surface,
                x + inset,
                y + inset,
                diameter,
                diameter,
                diameter / 2,
                ink,
            );
        } else {
            // Trace the two legs of the check at physical pixel resolution.
            let stroke = (size + 4) / 9;
            let unit = |v| (v * size + 9) / 18;
            let turn = unit(3u32);
            let length = unit(9u32);
            for offset in 0..=(length * amount + 127) / 255 {
                let px = unit(4u32) + offset;
                let py = unit(11u32) - offset.abs_diff(turn);
                crate::draw::fill_rounded_rect(
                    surface,
                    x + px as i32,
                    y + py as i32,
                    stroke,
                    stroke,
                    stroke / 2,
                    ink,
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Up,
    Down,
    Right,
    Left,
    Search,
    Plus,
    Close,
    Pin,
}

// A 14-point square in eighths of a point. Use round caps and sample the
// union of strokes once, so the joins stay as light as the straight edges.
fn symbol_ink(symbol: Symbol, x: i32, y: i32) -> bool {
    let diagonal = |x: i32, y: i32, start: i32, end: i32| {
        let t = ((x + y) / 2).clamp(start, end);
        (x - t) * (x - t) + (y - t) * (y - t) <= 36
    };
    let bar = |x: i32, y: i32, half: i32, top: i32, bottom: i32| {
        let (dx, dy) = ((x.abs() - half).max(0), (top - y).max(y - bottom).max(0));
        dx * dx + dy * dy <= 30
    };
    match symbol {
        // Head, two sides, collar and needle.
        Symbol::Pin => bar(x, y, 17, -36, -36) || bar(x.abs() - 12, y, 0, -36, 2)
            || bar(x, y, 25, 4, 4) || bar(x, y, 0, 4, 38),
        Symbol::Up => diagonal(-x.abs(), -y - 16, -32, 0),
        Symbol::Down => diagonal(-x.abs(), y - 16, -32, 0),
        Symbol::Left => diagonal(-x - 16, -y.abs(), -32, 0),
        Symbol::Right => diagonal(x - 16, -y.abs(), -32, 0),
        Symbol::Plus => {
            let (a,b) = (x.abs(),y.abs());
            a.min(b).pow(2) + (a.max(b)-37).max(0).pow(2) <= 42
        }
        Symbol::Close => diagonal(x.abs(), y.abs(), 0, 27),
        Symbol::Search => {
            let r2 = (x + 10) * (x + 10) + (y + 10) * (y + 10);
            (30 * 30..=42 * 42).contains(&r2) || diagonal(x, y, 16, 44)
        }
    }
}

pub(super) fn draw_symbol(s: &Surface, cx: i32, cy: i32, symbol: Symbol, color: u32) {
    // One scanline of coverage, no heap allocation or font dependency.
    let mut row = [0u32; 96];
    let side = crate::theme::scale(14).clamp(1, row.len() as u32) as i32;
    let coord = |i: i32| ((i * 2 + 1) * 14 + side / 2) / side - 56;
    for y in 0..side {
        for x in 0..side {
            let mut covered = 0;
            for dy in 0..4 {
                for dx in 0..4 {
                    covered += symbol_ink(symbol, coord(x * 4 + dx), coord(y * 4 + dy)) as u32;
                }
            }
            row[x as usize] = (color & 0x00ff_ffff) | ((((color >> 24) * covered + 8) / 16) << 24);
        }
        crate::draw::blit_argb(s, cx - side / 2, cy - side / 2 + y, side as u32, 1, &row);
    }
}
