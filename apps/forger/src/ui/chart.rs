//! The map: the land around drawn on paper, with the places somebody has
//! heard of, and a pointer to the next one while walking.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::land::hoard::{name, Chart};
use crate::land::{self, dice, Origin};
use crate::math::*;
use crate::paint::{mix, Painter};
use crate::state::GameState;

/// Places on the sheet along a side, how far they are apart in the world and
/// pixels of each.
const SIDE: i32 = 128;
const SCALE: i32 = 16;
const DOT: i32 = 3;
const SIZE: i32 = SIDE * DOT;
/// Rows that are drawn with every picture.
const FAST: i32 = 5;
const PAPER: u32 = 0xFFE4D3A8;
const INK: u32 = 0xFF3A2A1C;

pub struct Sheet {
    middle: [i32; 2],
    of: Origin,
    map: land::Map,
    /// Colours of the places, and the sheet as it is seen.
    colors: Vec<u32>,
    pixels: Vec<u32>,
    /// Heights of the row before.
    above: Vec<f32>,
    rows: i32,
    villages: Vec<([i32; 2], String)>,
}

impl Sheet {
    pub fn new(world: &crate::world::World, pos: V3) -> Self {
        let middle = [pos[0] as i32 / SCALE * SCALE, pos[2] as i32 / SCALE * SCALE];
        let half = SIDE * SCALE / 2;
        let mut villages = Vec::new();
        for i in 0..121 {
            let at = [middle[0] + (i % 11 - 5) * 192, middle[1] + (i / 11 - 5) * 192];
            let Some(v) = world.village(at[0], at[1]) else { continue };
            let at = [v.pos[0], v.pos[2]];
            if (at[0] - middle[0]).abs() < half - 40 && (at[1] - middle[1]).abs() < half - 40 {
                let name = v.station.then(|| world.lines.called(at)).flatten().unwrap_or_default();
                villages.push((at, name));
            }
        }
        let of = world.lines.of;
        Self { middle, of, map: land::Map::new(of), colors: alloc::vec![0; (SIDE * SIDE) as usize], pixels: alloc::vec![0; (SIZE * SIZE) as usize], above: alloc::vec![f32::MAX; SIDE as usize], rows: 0, villages }
    }

    /// The ink spreads from the top to the bottom.
    pub fn draw_on(&mut self) {
        for row in self.rows..(self.rows + FAST).min(SIDE) {
            let mut left = f32::MAX;
            for col in 0..SIDE {
                let (x, z) = (self.middle[0] + (col - SIDE / 2) * SCALE, self.middle[1] + (row - SIDE / 2) * SCALE);
                let look = if self.of.land == 0 { land::first_outlook(self.of.seed, x, z) } else { self.map.outlook(x, z) };
                let above = self.above[col as usize];
                let water = look.kind == 1.0;
                let slope = |other: f32| if other == f32::MAX { 0.0 } else { (look.height - other).clamp(-14.0, 14.0) };
                // Light from the north west, darker with the height.
                let shade = (slope(left) + slope(above)) * 0.022;
                let [r, g, b] = look.ground.map(|c| (sqrt(c) * 255.0) as u32);
                let tint = 0xFF00_0000 | r << 16 | g << 8 | b;
                let mut color = if water { 0xFF8FA9A6 } else { mix(PAPER, tint, 0.34) };
                if look.kind == 0.5 {
                    color = mix(color, 0xFF4C5A34, 0.42);
                }
                if !water {
                    color = if shade > 0.0 { mix(color, 0xFFFFF6DC, shade.min(0.5)) } else { mix(color, INK, (-shade).min(0.55)) };
                }
                (left, self.above[col as usize]) = (look.height, look.height);
                self.colors[(row * SIDE + col) as usize] = color;
            }
            self.wash(row);
        }
        self.rows = (self.rows + FAST).min(SIDE);
    }

    /// Paint between a row of places and the one before.
    fn wash(&mut self, row: i32) {
        let at = |x: i32, y: i32| self.colors[(y.clamp(0, row) * SIDE + x.clamp(0, SIDE - 1)) as usize];
        let last = if row == SIDE - 1 { DOT } else { 0 };
        for py in (row - 1).max(0) * DOT..row * DOT + last {
            let (cy, ky) = (py / DOT, (py % DOT) as f32 / DOT as f32);
            for px in 0..SIZE {
                // The rim of the sheet is worn.
                let rim = px.min(py).min(SIZE - 1 - px).min(SIZE - 1 - py);
                if (rim as u32) < dice(9, px / 3, py / 3, 2) % 4 {
                    continue;
                }
                let (cx, kx) = (px / DOT, (px % DOT) as f32 / DOT as f32);
                let color = mix(mix(at(cx, cy), at(cx + 1, cy), kx), mix(at(cx, cy + 1), at(cx + 1, cy + 1), kx), ky);
                let grain = (dice(7, px, py, 1) % 16) as f32 * 0.006;
                let old = (1.0 - rim as f32 / 26.0).max(0.0) * 0.4;
                self.pixels[(py * SIZE + px) as usize] = mix(color, 0xFF6B4A2A, grain + old);
            }
        }
    }
}

fn length_of(m: f32) -> String {
    if m < 995.0 { alloc::format!("{} m", (m * 0.1) as i32 * 10) } else { alloc::format!("{}.{} km", m as i32 / 1000, m as i32 / 100 % 10) }
}

fn charts(s: &GameState) -> &[Chart] {
    s.sim.charts.get(&crate::session::own(s)).map_or(&[], |c| c)
}

/// A thick line of dots.
fn stroke(p: &Painter, a: [f32; 2], b: [f32; 2], wide: i32, color: u32) {
    let far = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).max(1.0);
    for i in 0..=far as i32 {
        let k = i as f32 / far;
        let at = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
        p.fill(at[0] as i32 - wide / 2, at[1] as i32 - wide / 2, wide, wide, 1, color);
    }
}

pub fn draw(s: &GameState) {
    let Some(sheet) = &s.sheet else { return pointer(s) };
    let c = &s.canvas;
    let p = Painter::new(c);
    let (x0, y0) = ((s.canvas_w as i32 - SIZE) / 2, (s.canvas_h as i32 - SIZE) / 2 - 24);
    p.fill(x0 + 6, y0 + 9, SIZE, SIZE, 6, 0x50000000);
    p.image(x0, y0, SIZE as usize, &sheet.pixels, false);
    if sheet.rows < SIDE {
        return;
    }
    let (px, _, pz) = s.player.position();
    // On the sheet, and whether it is beyond its rim.
    let on = |x: f32, z: f32| {
        let at = [x - sheet.middle[0] as f32, z - sheet.middle[1] as f32].map(|v| v * DOT as f32 / SCALE as f32);
        let most = SIZE as f32 * 0.5 - 22.0;
        let far = at[0].abs().max(at[1].abs());
        let k = if far > most { most / far } else { 1.0 };
        ([x0 as f32 + SIZE as f32 * 0.5 + at[0] * k, y0 as f32 + SIZE as f32 * 0.5 + at[1] * k], far > most)
    };
    let label = |x: i32, y: i32, text: &str| {
        let w = libanyui_client::measure_text(text, 1, 11).0 as i32;
        if text.is_empty() {
            return;
        }
        let x = (x - w / 2).clamp(x0 + 10, x0 + SIZE - 10 - w);
        p.fill(x - 4, y - 1, w + 8, 16, 4, 0xB8EBDDB6);
        c.draw_text(x, y, INK, 1, 11, text);
    };
    for (at, name) in &sheet.villages {
        let ([x, y], _) = on(at[0] as f32, at[1] as f32);
        let (x, y) = (x as i32, y as i32);
        for (dx, dy) in [(-6, 0), (1, -3)] {
            p.fill(x + dx, y + dy, 7, 6, 0, INK);
            stroke(&p, [(x + dx - 1) as f32, (y + dy) as f32], [(x + dx + 3) as f32, (y + dy - 4) as f32], 2, INK);
            stroke(&p, [(x + dx + 3) as f32, (y + dy - 4) as f32], [(x + dx + 7) as f32, (y + dy) as f32], 2, INK);
        }
        label(x, y + 9, name);
    }
    for chart in charts(s) {
        let ([x, y], beyond) = on(chart.at[0] as f32, chart.at[2] as f32);
        if chart.seen {
            if !beyond {
                p.frame(x as i32 - 6, y as i32 - 6, 12, 12, 6, 2.0, INK);
            }
            continue;
        }
        stroke(&p, [x - 6.0, y - 6.0], [x + 6.0, y + 6.0], 3, 0xFFA8281E);
        stroke(&p, [x + 6.0, y - 6.0], [x - 6.0, y + 6.0], 3, 0xFFA8281E);
        let far = length([chart.at[0] as f32 - px, 0.0, chart.at[2] as f32 - pz]);
        let text = if beyond { alloc::format!("{}, {}", t(name(chart.kind)), length_of(far)) } else { String::from(t(name(chart.kind))) };
        label(x as i32, if y as i32 > y0 + SIZE - 40 { y as i32 - 24 } else { y as i32 + 9 }, &text);
    }
    // Where one stands and looks.
    let ([x, y], _) = on(px, pz);
    let (sin, cos) = sin_cos(s.player.yaw);
    let turn = |a: f32, b: f32| [x + a * cos + b * sin, y + a * sin - b * cos];
    for (a, b) in [((-5.0, -6.0), (0.0, 9.0)), ((5.0, -6.0), (0.0, 9.0)), ((-5.0, -6.0), (0.0, -3.0)), ((5.0, -6.0), (0.0, -3.0))] {
        stroke(&p, turn(a.0, a.1), turn(b.0, b.1), 3, INK);
    }
    label(x0 + SIZE - 30, y0 + 14, t("N"));
    stroke(&p, [(x0 + SIZE - 30) as f32, (y0 + 44) as f32], [(x0 + SIZE - 30) as f32, (y0 + 30) as f32], 2, INK);
    label(x0 + SIZE / 2, y0 + SIZE - 18, if charts(s).iter().any(|c| !c.seen) { t("Crosses mark old places. Something may still lie there.") } else { t("Old chests and friends in the villages show you more places.") });
}

/// Way and direction to the nearest place that has not been visited.
fn pointer(s: &GameState) {
    let (px, _, pz) = s.player.position();
    let way = |c: &Chart| [c.at[0] as f32 - px, 0.0, c.at[2] as f32 - pz];
    let Some(chart) = charts(s).iter().filter(|c| !c.seen).min_by(|a, b| length(way(a)).total_cmp(&length(way(b)))) else { return };
    // Those who drive or fight a fish have other things to read there.
    if s.backpack || s.orders || crate::session::engine(s).is_some() || s.sim.angling.line(crate::session::own(s)).is_some() {
        return;
    }
    let to = way(chart);
    let (sin, cos) = sin_cos(s.player.yaw);
    let (ahead, right) = (to[0] * sin - to[2] * cos, to[0] * cos + to[2] * sin);
    let turn = atan2(right, ahead);
    const WIDE: i32 = 190;
    let c = &s.canvas;
    let p = Painter::new(c);
    let (x, y) = (s.canvas_w as i32 / 2 - WIDE / 2, 14);
    p.panel(x, y, WIDE, 38, 10, 0x98242B32, 0xA8171C21);
    p.fill(x + 12, y + 28, WIDE - 24, 2, 1, 0x50FFFFFF);
    p.fill(x + WIDE / 2, y + 25, 1, 8, 0, 0x80FFFFFF);
    let at = (turn / 1.4).clamp(-1.0, 1.0) * (WIDE / 2 - 14) as f32;
    p.fill(x + WIDE / 2 + at as i32 - 4, y + 25, 9, 9, 4, super::ACCENT);
    let text = alloc::format!("{}   {}", t(name(chart.kind)), length_of(length(to)));
    let w = libanyui_client::measure_text(&text, 1, 12).0 as i32;
    c.draw_text(x + (WIDE - w) / 2, y + 6, 0xFFFFFFFF, 1, 12, &text);
}
