//! The old computer from close by: its screen, and the four wheels below it.

use alloc::vec::Vec;

use crate::math::sqrt;
use crate::paint::Painter;
use crate::state::GameState;
use crate::terminal::tube::{Tube, HIGH, WIDE};
use crate::terminal::{self, Press};

const RIM: i32 = 26;
/// Room for the wheels, and the size of one.
const FOOT: i32 = 74;
const WHEEL: [i32; 2] = [30, 50];

struct Layout {
    /// Points of the picture per point of the tube.
    size: i32,
    case: [i32; 4],
    screen: [i32; 2],
    wheels: [i32; 2],
}

fn layout(w: i32, h: i32) -> Layout {
    let size = ((w - RIM * 2 - 8) / WIDE as i32).min((h - RIM - FOOT - 60) / HIGH as i32).clamp(1, 4);
    let wide = [WIDE as i32 * size, HIGH as i32 * size];
    let case = [wide[0] + RIM * 2, wide[1] + RIM + FOOT];
    let at = [(w - case[0]) / 2, ((h - case[1]) / 2).max(4)];
    let across = 4 * WHEEL[0] + 3 * 6;
    Layout { size, case: [at[0], at[1], case[0], case[1]], screen: [at[0] + RIM, at[1] + RIM], wheels: [at[0] + (case[0] - across) / 2, at[1] + case[1] - FOOT + 12] }
}

impl Layout {
    fn wheel(&self, i: i32) -> [i32; 2] {
        [self.wheels[0] + i * (WHEEL[0] + 6), self.wheels[1]]
    }
}

/// A click or a touch. Beside the computer it gets up.
pub fn click(s: &mut GameState, x: i32, y: i32) {
    let l = layout(s.canvas_w as i32, s.canvas_h as i32);
    let now = anyos_std::sys::uptime_ms();
    let [cx, cy, cw, ch] = l.case;
    if !(cx..cx + cw).contains(&x) || !(cy..cy + ch).contains(&y) {
        return terminal::close(s);
    }
    for i in 0..4 {
        let [wx, wy] = l.wheel(i);
        if (wx - 3..wx + WHEEL[0] + 3).contains(&x) && (wy - 6..wy + WHEEL[1] + 6).contains(&y) {
            return s.terminal.roll(i as usize, if y < wy + WHEEL[1] / 2 { 1 } else { 9 }, now);
        }
    }
    if s.terminal.since.is_some() && y < cy + ch - FOOT {
        s.terminal.press(if x < cx + cw / 2 { Press::Left } else { Press::Right }, now);
    }
}

pub fn draw(s: &GameState) {
    let now = anyos_std::sys::uptime_ms();
    let p = Painter::new(&s.canvas);
    let (w, h) = (s.canvas_w as i32, s.canvas_h as i32);
    let l = layout(w, h);
    let [x, y, cw, ch] = l.case;
    p.fill(0, 0, w, h, 0, 0x90080A0C);
    p.panel(x, y, cw, ch, 16, 0xFF9BA3A6, 0xFF767E82);
    p.frame(x, y, cw, ch, 16, 1.5, 0x60FFFFFF);
    let [sx, sy] = l.screen;
    p.fill(sx - 8, sy - 8, WIDE as i32 * l.size + 16, HIGH as i32 * l.size + 16, 14, 0xFF24282A);
    let pixels = light(&s.terminal.picture(now), l.size as usize, s.terminal.since.is_some());
    p.image(sx, sy, WIDE * l.size as usize, &pixels, false);
    for i in 0..4 {
        let [wx, wy] = l.wheel(i);
        p.fill(wx - 2, wy - 2, WHEEL[0] + 4, WHEEL[1] + 4, 5, 0xFF24282A);
        let half = WHEEL[1] / 2;
        // A wheel is bright where it is nearest.
        p.panel(wx, wy, WHEEL[0], half, 3, 0xFF7C7A70, 0xFFE9E5D6);
        p.panel(wx, wy + half, WHEEL[0], WHEEL[1] - half, 3, 0xFFE9E5D6, 0xFF7C7A70);
        let number = [b'0' + s.terminal.wheels[i as usize]];
        s.canvas.draw_text(wx + WHEEL[0] / 2 - crate::paint::width("0", 24) / 2, wy + half - 15, 0xFF1C1E20, 1, 24, core::str::from_utf8(&number).unwrap_or(""));
        if s.terminal.since.is_none() && s.terminal.at == i as usize {
            p.frame(wx - 3, wy - 3, WHEEL[0] + 6, WHEEL[1] + 6, 6, 2.0, 0xFFF0C040);
        }
    }
    p.key(x + cw - RIM - p.key_width("Esc"), y + ch - 40, "Esc");
}

/// Points of the picture for the light on the tube: rows with gaps between
/// them, a glow around what is bright, and dark corners.
fn light(tube: &Tube, size: usize, on: bool) -> Vec<u32> {
    let mut out = Vec::with_capacity(WIDE * HIGH * size * size);
    for y in 0..HIGH {
        let rows = [tube.row(y.saturating_sub(1)), tube.row(y), tube.row((y + 1).min(HIGH - 1))];
        let v = y as f32 / HIGH as f32 * 2.0 - 1.0;
        let from = out.len();
        for x in 0..WIDE {
            let around: u32 = rows.iter().map(|r| r[x.saturating_sub(1)] as u32 + r[x] as u32 + r[(x + 1).min(WIDE - 1)] as u32).sum();
            let own = rows[1][x] as f32;
            let u = x as f32 / WIDE as f32 * 2.0 - 1.0;
            let shade = 1.0 - 0.32 * (u * u + v * v) * 0.8;
            let k = (own.max(around as f32 * 0.045) + if on { 9.0 } else { 0.0 }).min(255.0) * shade / 255.0;
            let part = |rest: f32, full: f32| (rest + (full - rest) * k) as u32;
            // Bright spots get a little white.
            let color = part(6.0, 60.0 + 100.0 * k) << 16 | part(12.0, 250.0) << 8 | part(9.0, 90.0 + 60.0 * k);
            // The glass is round at its corners.
            let (dx, dy) = ((u.abs() * 160.0 - 150.0).max(0.0), (v.abs() * 100.0 - 90.0).max(0.0));
            let cover = ((10.5 - sqrt(dx * dx + dy * dy)).clamp(0.0, 1.0) * 255.0) as u32;
            out.extend(core::iter::repeat_n(cover << 24 | color, size));
        }
        for line in 1..size {
            let gap = line + 1 == size && size > 1;
            for i in from..from + WIDE * size {
                let c = out[i];
                out.push(if gap { c & 0xFF00_0000 | (c & 0x00FE_FEFE) >> 1 } else { c });
            }
        }
    }
    out
}
