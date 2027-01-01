//! Overlay at the top right, below the menu bar, for the volume, the brightness
//! of the display, the microphone and the touchpad.
//!
//! Displays a compact rounded rect with a symbol, a bar, and
//! percentage text.  Appears on multimedia key presses, auto-dismisses
//! after 2 seconds.  Reuses a single compositor layer (no per-frame alloc).

use crate::compositor::{Compositor, Rect};

use super::theme;
// ── Layout Constants ──────────────────────────────────────────────────────

/// In units that the scale of the display multiplies
const HUD_W: u32 = 224;
const HUD_H: u32 = 44;
const RADIUS: u32 = 14;
const ICON_X: i32 = 16;
/// Distance to the menu bar and to the right edge
const MARGIN: i32 = 12;
/// Hidden above the screen. It slides out from behind the menu bar.
const HIDDEN_Y: i32 = -(HUD_H as i32) - 24;
fn hidden() -> i32 {
    theme::scale_i32(HIDDEN_Y)
}

/// Auto-dismiss timeout in ticks (converted from ms at runtime).
const DISMISS_MS: u32 = 2000;
/// Slide-in animation duration (ms).
const SLIDE_IN_MS: u32 = 150;
/// Slide-out (dismiss) animation duration (ms).
const SLIDE_OUT_MS: u32 = 150;

/// Volume bar dimensions.
const BAR_X: i32 = 46;
const BAR_Y: i32 = 19;
const BAR_W: u32 = 122;
const BAR_H: u32 = 6;

/// Font settings.
const FONT_ID: u16 = 0;
const FONT_SIZE: u16 = 12;

/// Animation ID constants (unique, won't collide with notification/button anims).
const ANIM_ID_Y: u32 = 0xFFFE_0000;

// ── VolumeHud ─────────────────────────────────────────────────────────────

/// Volume HUD overlay state.
pub(crate) struct VolumeHud {
    /// Compositor layer ID (None = not yet created).
    layer_id: Option<u32>,
    /// Whether the HUD is currently visible.
    visible: bool,
    /// Uptime tick when `show()` was last called.
    last_show_tick: u32,
    /// Dismiss timeout in ticks (computed from DISMISS_MS).
    dismiss_ticks: u32,
    /// Volume before mute (for toggle restore).
    pub saved_volume: u8,
    /// Animation set for slide-in/out.
    anims: anyos_std::anim::AnimSet,
    /// Whether the dismiss animation is running.
    dismissing: bool,
}

impl VolumeHud {
    /// Create a new (inactive) volume HUD.
    pub fn new() -> Self {
        let hz = anyos_std::sys::tick_hz().max(1);
        let dismiss_ticks = (DISMISS_MS as u64 * hz as u64 / 1000) as u32;
        VolumeHud {
            layer_id: None,
            visible: false,
            last_show_tick: 0,
            dismiss_ticks,
            saved_volume: 50,
            anims: anyos_std::anim::AnimSet::new(),
            dismissing: false,
        }
    }

    /// Show (or update) the volume HUD with the given volume level.
    pub fn show(
        &mut self,
        compositor: &mut Compositor,
        screen_width: u32,
        symbol: Symbol,
        volume: u8,
        muted: bool,
        menubar_layer_id: u32,
    ) {
        let (width, height) = (theme::scale(HUD_W), theme::scale(HUD_H));
        let margin = theme::scale_i32(MARGIN);
        let left = screen_width as i32 - width as i32 - margin;
        let target_y = super::window::menubar_height() as i32 + margin;
        let off_screen_y = hidden();

        // The scale of the display may have changed since the last time.
        if let Some(id) = self.layer_id {
            if compositor.get_layer(id).is_none_or(|l| (l.width, l.height) != (width, height)) {
                compositor.remove_layer(id);
                self.layer_id = None;
                self.visible = false;
            }
        }
        let layer_id = match self.layer_id {
            Some(id) => {
                // Reuse existing layer — reposition and make visible
                compositor.set_layer_visible(id, true);
                id
            }
            None => {
                // First show: create layer off-screen (will slide in)
                let id = compositor.add_layer(left, off_screen_y, width, height, false);
                if let Some(layer) = compositor.get_layer_mut(id) {
                    layer.has_shadow = true;
                }
                self.layer_id = Some(id);
                id
            }
        };

        // Render content
        if let Some(pixels) = compositor.layer_pixels(layer_id) {
            render_hud(pixels, width, height, symbol, volume, muted);
        }
        compositor.mark_layer_dirty(layer_id);

        // Only Y is animated
        compositor.move_layer(layer_id, left, off_screen_y);

        // Raise above windows, menubar above HUD
        compositor.raise_layer(layer_id);
        compositor.raise_layer(menubar_layer_id);

        // Slide-in animation (Y: off-screen → target_y)
        if !self.visible {
            self.anims.start(
                ANIM_ID_Y,
                off_screen_y * 1000,
                target_y * 1000,
                SLIDE_IN_MS,
                anyos_std::anim::Easing::EaseOut,
            );
        } else {
            // Already visible: snap to position, reset timer
            compositor.move_layer(layer_id, left, target_y);
            self.anims.remove(ANIM_ID_Y);
        }

        self.visible = true;
        self.dismissing = false;
        self.last_show_tick = anyos_std::sys::uptime();

        // Damage region
        compositor.add_damage(Rect::new(
            left - margin,
            0,
            width + 2 * margin as u32,
            target_y as u32 + height + 2 * margin as u32,
        ));
    }

    /// Tick the HUD: update animations, auto-dismiss.
    /// Returns `true` if the HUD is still active (caller should keep compositing).
    pub fn tick(&mut self, compositor: &mut Compositor) -> bool {
        if !self.visible {
            return false;
        }

        let layer_id = match self.layer_id {
            Some(id) => id,
            None => return false,
        };

        let now = anyos_std::sys::uptime();

        // Update slide animation
        if let Some(val) = self.anims.value(ANIM_ID_Y, now) {
            let py = val / 1000;
            // Keep X stable
            if let Some(layer) = compositor.get_layer(layer_id) {
                let x = layer.x;
                compositor.move_layer(layer_id, x, py);
            }
        }

        // Check auto-dismiss timeout
        if !self.dismissing {
            let elapsed = now.wrapping_sub(self.last_show_tick);
            if elapsed >= self.dismiss_ticks {
                self.start_dismiss(compositor);
            }
        }

        // Check if dismiss animation is complete
        if self.dismissing && !self.anims.is_active(ANIM_ID_Y, now) {
            // Animation done — hide layer
            compositor.set_layer_visible(layer_id, false);
            self.visible = false;
            self.dismissing = false;
            self.anims.remove(ANIM_ID_Y);
            return false;
        }

        self.anims.remove_done(now);
        true
    }

    /// Start the dismiss (slide-out) animation.
    fn start_dismiss(&mut self, compositor: &mut Compositor) {
        if self.dismissing {
            return;
        }
        self.dismissing = true;

        let layer_id = match self.layer_id {
            Some(id) => id,
            None => return,
        };

        // Get current Y position from layer
        let Some(current_y) = compositor.get_layer(layer_id).map(|l| l.y) else { return };

        self.anims.start(
            ANIM_ID_Y,
            current_y * 1000,
            hidden() * 1000,
            SLIDE_OUT_MS,
            anyos_std::anim::Easing::EaseIn,
        );
    }
}

// ── Rendering ─────────────────────────────────────────────────────────────

/// Samples per axis inside a pixel, for smooth edges at every scale
const GRID: u32 = 4;

/// Rectangle with round corners, in the units of the layout constants
fn inside(x: f32, y: f32, [left, top, width, height]: [f32; 4], radius: f32) -> bool {
    let beyond = |at: f32, from: f32, size: f32| (from + radius - at).max(at - (from + size - radius));
    let (dx, dy) = (beyond(x, left, width), beyond(y, top, height));
    if dx <= 0.0 || dy <= 0.0 {
        return dx <= radius && dy <= radius;
    }
    dx * dx + dy * dy <= radius * radius
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Symbol {
    Speaker,
    Sun,
    Microphone,
    Touchpad,
}
/// Disc with eight rays
fn sun(x: f32, y: f32) -> bool {
    let (dx, dy) = ((x - 9.0).abs(), y.abs());
    let square = dx * dx + dy * dy;
    if square <= 3.8 * 3.8 {
        return true;
    }
    let ring = square >= 5.8 * 5.8 && square <= 8.4 * 8.4;
    ring && (dx.min(dy) <= 0.8 || (dx - dy).abs() <= 1.1)
}
/// Surface with two buttons below, struck through when it is off
fn touchpad(x: f32, y: f32, off: bool) -> bool {
    let across = x - 9.0 - y;
    if off && across.abs() <= 2.6 {
        return across.abs() <= 1.0 && y.abs() <= 8.5;
    }
    let frame = inside(x, y, [0.0, -7.0, 18.0, 14.0], 2.5) && !inside(x, y, [1.4, -5.6, 15.2, 11.2], 1.2);
    let inner = (1.0..17.0).contains(&x);
    frame || inner && (2.0..3.4).contains(&y) || (x - 9.0).abs() <= 0.7 && (3.0..6.0).contains(&y)
}
/// Capsule in a holder on a stand, struck through when it is silent
fn microphone(x: f32, y: f32, muted: bool) -> bool {
    let dx = x - 9.0;
    if muted {
        let across = dx - y;
        if across.abs() <= 1.0 && y.abs() <= 7.5 {
            return true;
        }
        if across.abs() <= 2.6 {
            return false; // keeps the line apart from the shape
        }
    }
    let far = dx.abs();
    let round = |cy: f32, r: f32| dx * dx + (y - cy) * (y - cy) <= r * r;
    let capsule = far <= 2.6 && (-5.4..=0.4).contains(&y) || round(-5.4, 2.6) || round(0.4, 2.6);
    let holder = y >= 0.4 && round(0.4, 5.4) && !round(0.4, 4.0);
    capsule || holder || far <= 0.7 && (5.0..=8.0).contains(&y) || far <= 3.0 && (7.0..=8.2).contains(&y)
}
/// Speaker with one or two waves, or a cross when it is silent. The origin is
/// its left edge at half its height.
fn speaker(x: f32, y: f32, level: u8) -> bool {
    let far = y.abs();
    if (0.0..4.0).contains(&x) {
        return far <= 2.8;
    }
    if (4.0..9.0).contains(&x) {
        return far <= 2.8 + (x - 4.0);
    }
    if level == 0 {
        let (dx, dy) = (x - 15.0, y);
        return dx.abs() <= 3.2 && ((dx - dy).abs() <= 1.0 || (dx + dy).abs() <= 1.0);
    }
    let dx = x - 8.0;
    let square = dx * dx + y * y;
    let wave = |radius: f32| square >= radius * radius && square <= (radius + 1.6) * (radius + 1.6);
    dx > 0.0 && far <= dx * 0.9 && (wave(4.2) || level > 50 && wave(7.6))
}
fn mix(under: u32, over: u32, share: u32, whole: u32) -> u32 {
    let part = |shift: u32| {
        let (a, b) = (under >> shift & 255, over >> shift & 255);
        (a * (whole - share) + b * share) / whole << shift
    };
    under & 0xff00_0000 | part(16) | part(8) | part(0)
}

/// Render the volume HUD content into a pixel buffer.
fn render_hud(pixels: &mut [u32], w: u32, h: u32, symbol: Symbol, volume: u8, muted: bool) {
    let level = if muted { 0 } else { volume.min(100) };
    let unit = HUD_W as f32 / w as f32;
    let all = [0.0, 0.0, HUD_W as f32, HUD_H as f32];
    let inner = [1.0, 1.0, HUD_W as f32 - 2.0, HUD_H as f32 - 2.0];
    let bar = [BAR_X as f32, BAR_Y as f32, BAR_W as f32, BAR_H as f32];
    let round = BAR_H as f32 / 2.0;
    let filled = [bar[0], bar[1], (bar[2] * level as f32 / 100.0).max(bar[3]), bar[3]];
    let text = theme::color_hud_text();
    let whole = GRID * GRID;
    for y in 0..h {
        for x in 0..w {
            let mut hits = [0u32; 5];
            for i in 0..whole {
                let sx = (x as f32 + ((i % GRID) as f32 + 0.5) / GRID as f32) * unit;
                let sy = (y as f32 + ((i / GRID) as f32 + 0.5) / GRID as f32) * unit;
                let shapes = [
                    inside(sx, sy, all, RADIUS as f32),
                    inside(sx, sy, inner, RADIUS as f32 - 1.0),
                    inside(sx, sy, bar, round),
                    level > 0 && inside(sx, sy, filled, round),
                    {
                        let (x, y) = (sx - ICON_X as f32, sy - HUD_H as f32 / 2.0);
                        match symbol {
                            Symbol::Speaker => speaker(x, y, level),
                            Symbol::Sun => sun(x, y),
                            Symbol::Microphone => microphone(x, y, muted),
                            Symbol::Touchpad => touchpad(x, y, muted),
                        }
                    },
                ];
                for (n, hit) in hits.iter_mut().zip(shapes) {
                    *n += u32::from(hit);
                }
            }
            let back = theme::color_hud_bg();
            // A quiet edge: the text color at one part in eight
            let edge = (hits[0] - hits[1]) * 2;
            let mut color = mix(back, text, edge, whole * 16);
            color = mix(color, theme::color_hud_bar_bg(), hits[2], whole);
            color = mix(color, theme::color_hud_bar(), hits[3], whole);
            color = mix(color, text, hits[4], whole);
            let alpha = (back >> 24) * hits[0] / whole;
            if let Some(p) = pixels.get_mut((y * w + x) as usize) {
                *p = color & 0x00ff_ffff | alpha << 24;
            }
        }
    }

    let mut buf = [0u8; 5];
    let label = match symbol {
        Symbol::Touchpad => anyos_std::i18n::t(if muted { "Off" } else { "On" }),
        _ => fmt_percent(&mut buf, volume, muted),
    };
    let size = theme::scale(FONT_SIZE as u32) as u16;
    anyos_std::ui::window::font_render_buf(
        FONT_ID,
        size,
        pixels,
        w,
        h,
        theme::scale_i32(BAR_X + BAR_W as i32 + 10),
        (h as i32 - theme::scale_i32(FONT_SIZE as i32 + 2)) / 2,
        text,
        label,
    );
}

/// Format volume as "XX%" or "Mute" string.
fn fmt_percent<'a>(buf: &'a mut [u8; 5], vol: u8, muted: bool) -> &'a str {
    if muted {
        return anyos_std::i18n::t("Muted");
    }
    let mut pos = 0;
    if vol >= 100 {
        buf[pos] = b'1';
        pos += 1;
        buf[pos] = b'0';
        pos += 1;
        buf[pos] = b'0';
        pos += 1;
    } else if vol >= 10 {
        buf[pos] = b'0' + vol / 10;
        pos += 1;
        buf[pos] = b'0' + vol % 10;
        pos += 1;
    } else {
        buf[pos] = b'0' + vol;
        pos += 1;
    }
    buf[pos] = b'%';
    pos += 1;
    core::str::from_utf8(&buf[..pos]).unwrap_or("?")
}
