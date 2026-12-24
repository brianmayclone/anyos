//! The world with its time zones. The zone under the pointer lights up together
//! with every place that has the same time, a click chooses its city.
//! `tools/zone_map.py` writes the map and describes its format.
use alloc::{format, string::String, vec, vec::Vec};

pub struct City {
    pub id: String,
    /// On the grid of the map
    pub x: u32,
    pub y: u32,
}

pub struct World {
    pub width: u32,
    pub height: u32,
    pub cities: Vec<City>,
    /// 0 for water, else the city counted from 1
    grid: Vec<u16>,
}

/// How much white lies over the background, up to 255
const LAND: u32 = 84;
const LIT: u32 = 255;
/// The same hours at sea
const BAND: u32 = 26;

impl World {
    pub fn parse(data: &[u8]) -> Option<Self> {
        fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
            let (head, tail) = (rest.get(..n)?, rest.get(n..)?);
            *rest = tail;
            Some(head)
        }
        let word = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        let mut rest = data.strip_prefix(b"ZMAP")?;
        let head = take(&mut rest, 6)?;
        let (width, height) = (word(head) as u32, word(&head[2..]) as u32);
        let mut cities = Vec::new();
        for _ in 0..word(&head[4..]) {
            let place = take(&mut rest, 5)?;
            let id = core::str::from_utf8(take(&mut rest, place[4] as usize)?).ok()?;
            cities.push(City { id: id.into(), x: word(place) as u32, y: word(&place[2..]) as u32 });
        }
        let size = (width * height) as usize;
        let mut grid = Vec::with_capacity(size);
        for run in rest.chunks_exact(3) {
            let city = word(run);
            if city as usize > cities.len() || grid.len() + run[2] as usize > size {
                return None;
            }
            grid.resize(grid.len() + run[2] as usize, city);
        }
        (width > 0 && height > 0 && grid.len() == size).then_some(Self { width, height, cities, grid })
    }

    /// The city whose time counts at a point, at sea the closest one.
    pub fn city_at(&self, x: u32, y: u32) -> Option<usize> {
        let (x, y) = (x.min(self.width - 1), y.min(self.height - 1));
        match self.grid[(y * self.width + x) as usize] {
            0 => (0..self.cities.len()).min_by_key(|&n| {
                let c = &self.cities[n];
                let dx = c.x.abs_diff(x);
                // The map goes on at the other edge.
                let (dx, dy) = (dx.min(self.width - dx) as u64, c.y.abs_diff(y) as u64);
                dx * dx + dy * dy
            }),
            city => Some(city as usize - 1),
        }
    }

    /// Opacity of the white over the background for a picture of `w` times `h`
    /// pixels. `offsets` are the seconds east of UTC of every city.
    pub fn light(&self, w: u32, h: u32, offsets: &[i32], lit: i32) -> Vec<u8> {
        let mut weight = vec![0u32; self.cities.len() + 1];
        for (weight, &offset) in weight[1..].iter_mut().zip(offsets) {
            *weight = if offset == lit { LIT } else { LAND };
        }
        // At sea a zone is fifteen degrees wide.
        let sea = |x: u32| {
            let hours = ((x * 48 / self.width) as i32 - 23).div_euclid(2);
            if hours * 3600 == lit { BAND } else { 0 }
        };
        let columns: Vec<(u32, u32, u32)> = (0..w)
            .map(|x| {
                let from = x * self.width / w;
                (from, ((x + 1) * self.width / w).max(from + 1), sea(from))
            })
            .collect();
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let top = y * self.height / h;
            let bottom = ((y + 1) * self.height / h).max(top + 1);
            for &(from, to, water) in &columns {
                let mut sum = 0;
                for row in top..bottom {
                    let row = (row * self.width) as usize;
                    for &city in &self.grid[row + from as usize..row + to as usize] {
                        sum += if city == 0 { water } else { weight[city as usize] };
                    }
                }
                out.push((sum / ((to - from) * (bottom - top))) as u8);
            }
        }
        out
    }
}

/// The time of day as it is written on the map
fn clock(local: i64) -> String {
    let minutes = local.rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(not(test))]
pub use view::Map;

#[cfg(not(test))]
mod view {
    use super::*;
    use crate::zone_picker;
    use alloc::rc::Rc;
    use anyos_std::{fs, timezone};
    use core::cell::RefCell;
    use libanyui_client as ui;
    use ui::Widget;

    struct State {
        canvas: ui::Canvas,
        world: World,
        /// Lines of the list of zones, in the order of the cities
        lines: Vec<String>,
        rules: Vec<timezone::Zone>,
        chosen: Option<usize>,
        under: Option<usize>,
        size: (u32, u32),
        /// What the picture shows: scale, minute, city
        drawn: (u32, i64, Option<usize>),
    }

    #[derive(Clone)]
    pub struct Map(Rc<RefCell<State>>);

    impl Map {
        /// `None` without the list of zones. `chosen` is told the name of a zone
        /// after a click has set it.
        pub fn new(parent: &ui::View, w: u32, h: u32, chosen: impl Fn(&str) + 'static) -> Option<Self> {
            let mut world = World::parse(include_bytes!("introduction/zones.map"))?;
            let list = fs::read_to_string(timezone::LIST_PATH).ok()?;
            let (mut lines, mut rules) = (Vec::new(), Vec::new());
            for city in &world.cities {
                let line = list.lines().find(|line| zone_picker::id(line) == city.id);
                // A city the list no longer knows keeps its place in the order.
                let line = line.unwrap_or("UTC\tUTC0\t");
                rules.push(timezone::parse_line(line)?.1);
                lines.push(String::from(line));
            }
            world.cities.iter_mut().zip(&lines).for_each(|(c, l)| c.id = zone_picker::id(l).into());
            let canvas = ui::Canvas::new(w, h);
            canvas.set_position(0, 0);
            canvas.set_interactive(true);
            parent.add(&canvas);
            let state = State {
                canvas, world, lines, rules, chosen: None, under: None, size: (w, h), drawn: (0, 0, None),
            };
            let map = Self(Rc::new(RefCell::new(state)));
            map.follow();
            let own = map.clone();
            canvas.on_mouse_move(move |x, y| own.point(x, y));
            let own = map.clone();
            canvas.on_mouse_leave(move |_| {
                own.0.borrow_mut().under = None;
                own.refresh();
            });
            let own = map.clone();
            canvas.on_mouse_down(move |x, y, _| {
                own.point(x, y);
                let id = {
                    let s = own.0.borrow();
                    let Some(city) = s.under else { return };
                    if !timezone::set_system(&s.lines[city]) {
                        return;
                    }
                    s.world.cities[city].id.clone()
                };
                own.follow();
                chosen(&id);
            });
            Some(map)
        }

        /// Show the zone of the system, after it was chosen elsewhere.
        pub fn follow(&self) {
            let id = timezone::system_id();
            {
                let mut s = self.0.borrow_mut();
                s.chosen = s.world.cities.iter().position(|c| c.id == id);
            }
            self.refresh();
        }

        fn point(&self, x: i32, y: i32) {
            {
                let mut s = self.0.borrow_mut();
                let (w, h) = s.size;
                let (x, y) = (x.clamp(0, w as i32 - 1) as u32, y.clamp(0, h as i32 - 1) as u32);
                s.under = s.world.city_at((2 * x + 1) * s.world.width / (2 * w), (2 * y + 1) * s.world.height / (2 * h));
            }
            self.refresh();
        }

        /// Draw again if the zone, the minute or the scale is a new one.
        pub fn refresh(&self) {
            let mut s = self.0.borrow_mut();
            let now = timezone::now_utc();
            let city = s.under.or(s.chosen);
            let state = (ui::theme::get_scale_factor(), now / 60, city);
            if s.drawn != state {
                s.drawn = state;
                s.draw(now, city, state.0);
            }
        }
    }

    /// Straight colour over an opaque one
    fn over(old: &mut u32, colour: u32, alpha: u32) {
        let mix = |shift: u32| {
            let (a, b) = (*old >> shift & 255, colour >> shift & 255);
            (a * (255 - alpha) + b * alpha + 127) / 255 << shift
        };
        *old = 0xFF00_0000 | mix(16) | mix(8) | mix(0);
    }

    impl State {
        fn draw(&self, now: i64, city: Option<usize>, mut scale: u32) {
            let (mut w, mut h) = (ui::dpi::scale_size(self.size.0, scale), ui::dpi::scale_size(self.size.1, scale));
            if self.canvas.get_stride() != w && !self.canvas.set_pixel_size(w, h) {
                scale = 100;
                (w, h) = self.size;
            }
            let px = |n| ui::dpi::scale_size(n, scale);
            let offsets: Vec<i32> = self.rules.iter().map(|rule| rule.offset_at(now)).collect();
            let lit = city.map_or(i32::MAX, |city| offsets[city]);
            // The blue of the other pages, see `assets/icons/scenes`
            let (light, dark) = ((0x8F, 0xBC, 0xEB), (0x3F, 0x72, 0xBB));
            let mut pixels = Vec::with_capacity((w * h) as usize);
            for (n, alpha) in self.world.light(w, h, &offsets, lit).into_iter().enumerate() {
                let (x, y) = (n as u32 % w, n as u32 / w);
                let at = x * 100 / w + y * 156 / h;
                let mix = |a: u32, b: u32| (a * (256 - at) + b * at) >> 8;
                let mut colour = mix(light.0, dark.0) << 16 | mix(light.1, dark.1) << 8 | mix(light.2, dark.2);
                over(&mut colour, 0xFF_FFFF, alpha as u32);
                pixels.push(colour);
            }
            let Some(city) = city else { return self.canvas.copy_pixels_from(&pixels) };
            let place = &self.world.cities[city];
            let (x, y) = (place.x * w / self.world.width, place.y * h / self.world.height);
            // A dot with a ring, then name and time on a plate
            for (radius, colour) in [(px(6), 0xFF_FFFF), (px(4), 0xE8_5D2A)] {
                plate(&mut pixels, w, h, (x as i32 - radius as i32, y as i32 - radius as i32, 2 * radius, 2 * radius), colour, 255);
            }
            let text = format!("{}  {}", zone_picker::city(&place.id), clock(now + offsets[city] as i64));
            let font = px(13);
            let (tw, th) = ui::measure_text(&text, 1, font as u16);
            let (pw, ph) = (tw + px(22), px(26));
            let left = (x as i32 - pw as i32 / 2).clamp(px(8) as i32, (w - pw - px(8)) as i32);
            let above = y as i32 - ph as i32 - px(12) as i32;
            let top = if above < px(8) as i32 { (y + px(12)) as i32 } else { above };
            plate(&mut pixels, w, h, (left, top, pw, ph), 0x12_2747, 224);
            self.canvas.copy_pixels_from(&pixels);
            let y = top + (ph as i32 - th as i32) / 2;
            self.canvas.draw_text(left + px(11) as i32, y, 0xFFFF_FFFF, 1, font as u16, &text);
        }
    }

    /// A shape with round ends
    fn plate(pixels: &mut [u32], w: u32, h: u32, (left, top, pw, ph): (i32, i32, u32, u32), colour: u32, alpha: u32) {
        let radius = ph as i32;
        for y in 0..ph {
            let dy = 2 * y as i32 + 1 - radius;
            for x in 0..pw {
                let dx = (radius - (2 * x.min(pw - 1 - x) + 1) as i32).max(0);
                let inside = ((radius + 1) * (radius + 1) - dy * dy - dx * dx).clamp(0, 4 * radius) as u32;
                let (px, py) = (left + x as i32, top + y as i32);
                if inside > 0 && px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                    over(&mut pixels[(py as u32 * w + px as u32) as usize], colour, alpha * inside / (4 * ph));
                }
            }
        }
    }
}
