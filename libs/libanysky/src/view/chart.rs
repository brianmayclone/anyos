//! The engraver's sea chart. Only its paper and relief drawings are baked.
//! Ports, destinations and flights are placed from the current world on every draw.

use super::dress::Part;
use super::gl::Gl;
use super::plates::{Area, Plates, FLAT, FULL_PAGE};
use crate::rules::sites::{self, Site};
use crate::rules::World;

mod islands;
mod paper;

const WIDTH: usize = 768;
const PAPER_HEIGHT: usize = 640;
const TILE: usize = 144;
const COLS: usize = WIDTH / TILE;
const HEIGHT: usize = PAPER_HEIGHT + sites::COUNT.div_ceil(COLS) * TILE;

fn tile(site: Site) -> [usize; 2] {
    let n = site as usize;
    [n % COLS * TILE, PAPER_HEIGHT + n / COLS * TILE]
}

// Sample texel centres so linear filtering cannot pick up the neighbouring print.
fn uv(x: usize, y: usize, w: usize, h: usize) -> [f32; 4] {
    [
        (x as f32 + 0.5) / WIDTH as f32,
        (y as f32 + 0.5) / HEIGHT as f32,
        ((x + w) as f32 - 0.5) / WIDTH as f32,
        ((y + h) as f32 - 0.5) / HEIGHT as f32,
    ]
}

fn land(site: Site) -> bool {
    !matches!(site, Site::Home | Site::Orbit)
}

pub(super) fn upload(gl: &mut dyn Gl) -> u32 {
    let mut page = paper::paper(WIDTH, PAPER_HEIGHT);
    page.resize(WIDTH * HEIGHT * 4, 0);
    for site in sites::ALL.into_iter().filter(|&s| land(s)) {
        let [x, y] = tile(site);
        let print = islands::island(site, TILE);
        for (row, pixels) in print.chunks_exact(TILE * 4).enumerate() {
            let start = ((y + row) * WIDTH + x) * 4;
            page[start..start + pixels.len()].copy_from_slice(pixels);
        }
    }
    gl.texture(None, [WIDTH as i32, HEIGHT as i32], &page, false)
}

/// One projection serves the engraving, flight paths, lights and hit targets.
pub(crate) struct Chart {
    area: Area,
    step: f32,
}

impl Chart {
    pub(crate) fn new(area: Area, k: f32) -> Self {
        let step = ((area.w - 100.0 * k) / 124.0).min((area.h - 70.0 * k) / 100.0);
        Self { area, step }
    }

    pub(crate) fn spot(&self, site: Site) -> [f32; 2] {
        let [x, y] = site.place().at;
        [
            self.area.x + self.area.w / 2.0 + (x + 2) as f32 * self.step,
            self.area.y + self.area.h / 2.0 + (y + 9) as f32 * self.step,
        ]
    }

    fn relief_area(&self, site: Site) -> Area {
        let side = self.step
            * match site {
                Site::Archive | Site::Launch => 35.0,
                Site::Spring | Site::Storm => 40.0,
                _ => 36.0,
            };
        let [x, y] = self.spot(site);
        Area::new(x - side / 2.0, y - side * 0.52, side, side)
    }

    /// The engraved relief within its transparent square, or the mechanism around a beacon.
    pub(crate) fn target(&self, site: Site, k: f32) -> Area {
        let [x, y] = self.spot(site);
        if !land(site) {
            let left = if site == Site::Orbit { 31.0 } else { 16.0 };
            return Area::new(x - left * k, y - 16.0 * k, (left + 16.0) * k, 32.0 * k);
        }
        let side = self.relief_area(site).w;
        Area::new(x - 0.38 * side, y - 0.28 * side, 0.76 * side, 0.56 * side)
    }

    pub(crate) fn draw(&self, p: &mut Plates, world: &World) {
        let first = p.v.len() / FLAT;
        let paper = self.area.inner(2.0 * p.scale);
        p.sheet(FULL_PAGE, paper, uv(0, 0, WIDTH, PAPER_HEIGHT), [1.0; 4], [1.0; 4]);
        for site in sites::ALL.into_iter().filter(|&s| land(s) && world.sighted(s)) {
            let area = self.relief_area(site);
            let [tx, ty] = tile(site);
            p.sheet(FULL_PAGE, area, uv(tx, ty, TILE, TILE), [1.0; 4], [1.0; 4]);
        }
        p.chart = Some(first..p.v.len() / FLAT);
        self.instruments(p);
        p.frame(self.area, false);
    }

    fn instruments(&self, p: &mut Plates) {
        let a = self.area;
        let k = p.scale;
        let wheel = |p: &mut Plates, part, x, y, side, light| {
            let d = side * k;
            let rect = Area::new(x - d / 2.0, y - d / 2.0, d, d);
            p.part(
                part,
                Area {
                    x: rect.x + 1.1 * k,
                    y: rect.y + 1.8 * k,
                    ..rect
                },
                0.25,
            );
            p.part(part, rect, light);
        };
        let l = a.x + 10.0 * k;
        let t = a.y + 10.0 * k;
        for (x, y, size, part) in [
            (30.0, 31.0, 40.0, Part::Gear),
            (56.0, 14.0, 23.0, Part::Small),
            (13.0, 56.0, 25.0, Part::Small),
        ] {
            wheel(p, part, l + x * k, t + y * k, size, 0.87);
        }
        let right = a.x + a.w - 12.0 * k;
        let bottom = a.y + a.h - 12.0 * k;
        wheel(p, Part::Small, right - 51.0 * k, bottom - 10.0 * k, 23.0, 0.78);
        let dial = [right - 19.5 * k, bottom - 22.0 * k];
        wheel(p, Part::Dial, dial[0], dial[1], 37.0, 0.86);
        p.needle(dial, 18.0 * k, 0.64, false);
    }

    /// The orbital dock is a brass spindle on the chart, with the beacon at its hub.
    pub(crate) fn dock(&self, p: &mut Plates) {
        let [x, y] = self.spot(Site::Orbit);
        let k = p.scale;
        let axle = Area::new(x - 31.0 * k, y - 4.5 * k, 40.0 * k, 9.0 * k);
        p.fade(axle, [0.67, 0.49, 0.28, 1.0], [0.25, 0.17, 0.10, 1.0]);
        for dx in [-27.0, -20.0, -12.0] {
            p.part(Part::Knob, Area::new(x + dx * k, y - 6.0 * k, 4.0 * k, 12.0 * k), 0.85);
        }
        p.part(
            Part::Gear,
            Area::new(x - 14.0 * k, y - 14.0 * k, 28.0 * k, 28.0 * k),
            0.82,
        );
    }
}

impl Plates {
    /// Soft ink behind the illuminated names, fading at both ends like a rubbed transfer.
    pub(crate) fn chart_label(
        &mut self,
        letters: &super::letters::Letters,
        [x, y]: [f32; 2],
        w: f32,
        color: super::plates::Color,
        name: &str,
    ) {
        use super::letters::{Font, DOT};
        // The soft-dot UVs are in the full, combined plate atlas.
        let [u, v, r, b] = DOT;
        let mid = (u + r) / 2.0;
        let k = self.scale;
        let h = letters.height[Font::Small as usize];
        let cap = 7.0 * k;
        let top = y - 5.0 * k;
        let high = h + 10.0 * k;
        let shade = [0.10, 0.12, 0.075, 0.94];
        let mut band = |left, wide, u0, u1| {
            self.sheet(
                FULL_PAGE,
                Area::new(left, top, wide, high),
                [u0, v, u1, b],
                shade,
                shade,
            )
        };
        band(x - cap, cap, u, mid);
        band(x, w, mid, mid);
        band(x + w, cap, mid, r);
        self.text(letters, Font::Small, [x, y + 0.8 * k], [0.10, 0.10, 0.055, 1.0], name);
        self.text(letters, Font::Small, [x, y], color, name);
    }
}
