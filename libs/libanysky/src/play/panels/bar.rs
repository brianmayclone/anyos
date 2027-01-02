//! Numbers above, the stock at the left and what to do next.

use super::*;
use crate::view::meters::{self, Meter};

/// From the right to the left.
const SWITCHES: [(&str, Act); 14] = [
    ("Menü", Act::Open(Window::Menu)), ("?", Act::Open(Window::Help)), ("Signal", Act::View),
    ("Logbuch", Act::Open(Window::Log)), ("LOTSE", Act::Open(Window::Lotse)),
    ("Karte", Act::Open(Window::Isles)), ("Handel", Act::Open(Window::Trade)), ("Gebäude", Act::Open(Window::Plants)), ("Bewohner", Act::Open(Window::Homes)), ("Forschung", Act::Open(Window::Research)),
    ("×4", Act::Speed(4)), ("×2", Act::Speed(2)), ("×1", Act::Speed(1)), ("II", Act::Speed(0)),
];

/// How much wider the button of the signal view is with the slide in it.
const SLIDE: f32 = 38.0;

impl Draw<'_> {
    pub(super) fn top(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let h = 46.0 * k;
        let narrow = self.narrow();
        let high = self.head();
        let bar = Area::new(-8.0 * k, -12.0 * k, self.width() + 16.0 * k, high + 14.0 * k);
        self.p.fill(Area::new(0.0, high + 2.0 * k, self.width(), 4.0 * k), [0.0, 0.0, 0.0, 0.35]);
        self.p.iron(bar);
        self.p.frame(bar, false);
        self.spots.push((bar, Act::Nothing));
        let mut x = 12.0 * k;
        let (y1, y2) = (6.0 * k, 22.0 * k);
        let orbit = w.site == Site::Orbit;
        let mut pairs: Vec<(&str, String, Color, f32)> = Vec::new();
        pairs.push(("Kronen", number(w.crowns), GOLD, 52.0));
        for (level, name) in LEVELS.iter().enumerate() {
            let (people, jobs) = (w.people(level as u8 + 1), w.jobs(level as u8));
            if level > 0 && people == 0 && jobs == 0 {
                continue;
            }
            pairs.push((name, say!("{} / {}", people, jobs), if people < jobs { RED } else { INK }, 54.0));
        }
        let (tons, most) = w.weight();
        let sum = |power: bool| w.nets.iter().filter(|n| n.power == power).fold((0, 0), |a, n| (a.0 + n.supply, a.1 + n.demand));
        let (load, name, unit) = if orbit { (Meter::Heat, "Wärme", "kW") } else { (Meter::Load, "Last", "t") };
        let dials: Vec<(Meter, &str, i32, i32, String)> = [(Meter::Steam, "Dampf", sum(false), "kW"), (Meter::Power, "Strom", sum(true), "kW"), (load, name, (most, tons), unit)]
            .into_iter()
            .filter(|(_, _, (supply, demand), _)| *supply > 0 || *demand > 0)
            .map(|(meter, name, (supply, demand), unit)| (meter, name, supply, demand, say!("{} / {} {}", demand, supply, unit)))
            .collect();
        let wide = |d: &Self, name: &str, value: &str| d.l.width(Font::Small, name).max(d.l.width(Font::Text, value));
        // Where there is little room the instruments lose what is mounted beside
        // them, then their numbers.
        let words: f32 = pairs.iter().map(|p| wide(self, p.0, &p.1).max(p.3 * k) + 16.0 * k).sum();
        let (whole, case) = (meters::SIZE[0] * k, 2.0 * meters::CASE * k);
        let all = |one: f32| words + dials.iter().map(|d| one + 6.0 * k + wide(self, d.1, &d.4) + 16.0 * k).sum::<f32>();
        let room = self.width() - 20.0 * k - if narrow { 0.0 } else { self.switches() };
        let (alone, told) = (all(whole) > room, all(case) <= room);
        let one = if alone { case } else { whole };
        for (name, value, c, least) in &pairs {
            self.text(Font::Small, x, y1, PALE, name);
            self.text(Font::Text, x, y2, *c, value);
            x += wide(self, name, value).max(least * k) + 16.0 * k;
        }
        for (meter, name, supply, demand, text) in &dials {
            let short = demand > supply;
            self.p.meter(*meter, [x + one / 2.0, 22.0 * k], k, *demand as f32 / (*supply).max(1) as f32 * meters::FULL, short, alone, self.s.clock);
            let dial_width = if told { one + 6.0 * k + wide(self, name, text) } else { one };
            if *name == "Strom" && self.hot(Area::new(x, 2.0 * k, dial_width, case)) {
                let loss: i32 = w.nets.iter().filter(|net| net.power).map(|net| net.loss).sum();
                self.late = Some((x.min(self.width() - 340.0 * k), h + 4.0 * k, say!("Strom {} · Netzverluste {} kW", text, loss)));
            }
            if told {
                self.text(Font::Small, x + one + 6.0 * k, y1, PALE, name);
                self.text(Font::Text, x + one + 6.0 * k, y2, if short { RED } else { INK }, text);
                x += dial_width + 16.0 * k;
            } else {
                if *name != "Strom" && self.hot(Area::new(x, 2.0 * k, one, case)) {
                    self.late = Some((x.min(self.width() - 180.0 * k), h + 4.0 * k, say!("{}: {}", name, text)));
                }
                x += one + 6.0 * k;
            }
        }

        self.ornaments(x, h);
        let by = if narrow { h + 3.0 * k } else { 8.0 * k };
        let mut x = self.width() - 10.0 * k;
        let bh = 28.0 * k;
        // In the smallest windows make room for the slide by trimming the margins.
        let trim = (self.switches() + 5.0 * k - self.width()).max(0.0) / SWITCHES.len() as f32;
        for (text, act) in SWITCHES {
            let slide = if act == Act::View { self.slide_width() } else { 0.0 };
            let w = self.l.width(Font::Text, text) + 16.0 * k - trim + slide;
            x -= w;
            let on = match act {
                Act::Open(w) => self.s.window == Some(w) || (w == Window::Isles && matches!(self.s.window, Some(Window::Ships | Window::Space))) || (w == Window::Lotse && self.s.window == Some(Window::Rules)),
                Act::View => self.s.signal,
                Act::Speed(n) => self.s.speed == n,
                _ => false,
            };
            let a = Area::new(x, by, w, bh);
            if slide > 0.0 {
                self.p.button(a, self.hot(a), on);
                self.centered(Font::Text, Area { w: w - slide, ..a }, [0.10, 0.06, 0.03, 1.0], text);
                self.spots.push((a, act));
                self.slide(Area::new(x + w - slide, by, slide, bh));
            } else {
                self.button(a, act, on, text);
            }
            x -= 5.0 * k;
        }
        self.weather();
        self.almanac();
    }

    /// The little slide in the button of the signal view: hides what is well.
    fn slide(&mut self, a: Area) {
        let k = self.k;
        let on = self.s.hide_green;
        let (left, right, y) = (a.x + 9.0 * k, a.x + 23.0 * k, a.y + a.h / 2.0);
        // A groove with round ends, lit when it is on, and the knob in it.
        for (r, c) in [(8.0 * k, [0.10, 0.06, 0.03, 1.0]), (6.5 * k, if on { [0.16, 0.50, 0.24, 1.0] } else { [0.30, 0.23, 0.16, 1.0] })] {
            self.p.fill(Area::new(left, y - r, right - left, 2.0 * r), c);
            self.p.dot([left, y], r, c);
            self.p.dot([right, y], r, c);
        }
        let x = if on { right } else { left };
        self.p.dot([x, y], 6.0 * k, [0.10, 0.06, 0.03, 1.0]);
        self.p.dot([x, y], 5.0 * k, if self.hot(a) { [1.0, 0.97, 0.88, 1.0] } else { INK });
        // Above the button, so that a click here does not leave the view.
        self.spots.push((a, Act::HideGreen));
        if self.hot(a) {
            let text = say!("{}: {}", "Grün ausblenden", if on { "An" } else { "Aus" });
            let wide = self.l.width(Font::Text, &text) + 28.0 * k;
            self.late = Some((a.x.min(self.width() - wide), self.head() + 4.0 * k, text));
        }
    }
    /// The slide is only there while the signal view is.
    pub(super) fn slide_width(&self) -> f32 {
        if self.s.signal { SLIDE * self.k } else { 0.0 }
    }

    /// Weather and storm warning below the bar.
    fn weather(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let now = w.now;
        let name = |n: u8| ["", "Schwacher Sturm", "Sturm", "Schwerer Sturm"][n as usize & 3];
        let early = w.storm_warning();
        let (text, c) = match w.next_storm() {
            None => (say!("Orbit, Sonne {} %", w.sun() / 10), INK),
            Some((begin, end, n)) if now >= begin && now < end => (say!("{}: noch {}", name(n), clock(end - now)), RED),
            Some((begin, _, n)) if begin - now.min(begin) <= early => (say!("{} in {}", name(n), clock(begin - now.min(begin))), GOLD),
            _ => (say!("Tag {}, {}, Wind {} kW", now / weather::DAY + 1, if w.sun() > 0 { "hell" } else { "Nacht" }, w.wind()), INK),
        };
        let text = say!("{}: {}", w.site.place().name, text);
        let wide = self.l.width(Font::Small, &text) + 20.0 * k;
        let a = Area::new(self.width() - wide - 8.0 * k, self.head() + 6.0 * k, wide, self.high(Font::Small) + 10.0 * k);
        self.plate(a);
        self.text(Font::Small, a.x + 10.0 * k, a.y + 5.0 * k, c, &text);
        if self.s.settings.get(Setting::Rate) == 1 {
            let text = say!("{} Bilder/s", format!("{:.0}", self.s.fps));
            let x = a.x - self.l.width(Font::Small, &text) - 10.0 * k;
            self.text(Font::Small, x, a.y + 5.0 * k, INK, &text);
        }
    }

    /// How wide all switches at the right are.
    pub(super) fn switches(&self) -> f32 {
        SWITCHES.iter().map(|s| self.l.width(Font::Text, s.0) + 21.0 * self.k).sum::<f32>() + 10.0 * self.k + self.slide_width()
    }
    /// How high the bar above is. In narrow windows the switches get a row of their own.
    pub(super) fn head(&self) -> f32 {
        if self.narrow() { 80.0 * self.k } else { 46.0 * self.k }
    }

    /// Works between the numbers and the buttons, as far as there is room.
    pub(super) fn ornaments(&mut self, left: f32, h: f32) {
        let k = self.k;
        let right = self.width() - if self.narrow() { 6.0 * k } else { self.switches() };
        let (mid, y) = ((left + right) / 2.0, h / 2.0 - 1.0 * k);
        if right - left > 120.0 * k {
            self.p.vessel([mid, y], 100.0 * k, self.s.clock);
        }
        if right - left > 230.0 * k {
            for (x, dy, part) in [(-84.0, 3.0, Part::Small), (84.0, 3.0, Part::Small), (-57.0, 0.0, Part::Screw), (57.0, 0.0, Part::Screw)] {
                self.p.piece(part, [mid + x * k, y + dy * k], 0.9);
            }
        }
    }

    /// Draw the goods on the current island and return the width for the adjacent panel.
    pub(super) fn stock(&mut self) -> f32 {
        let k = self.k;
        let w = &self.s.world;
        let show = self.shown();
        let room = w.room();
        let row = 22.0 * k;
        let top = self.head() + 8.0 * k;
        // Leave room for the building tools below the stock.
        let available = self.p.size[1] - top - (140.0 + 26.0) * k;
        let columns = match self.s.settings.get(Setting::Stock) {
            1 => 2,
            2 => 1,
            _ if show.len() as f32 * row > available => 2,
            _ => 1,
        };
        let rows = show.len().div_ceil(columns);
        // Move a little closer before turning pages.
        let row = if (rows as f32 * 20.0 * k..rows as f32 * row).contains(&available) { available / rows as f32 } else { row };
        let paged = rows > 1 && rows as f32 * row > available;
        let footer = if paged { 30.0 * k } else { 0.0 };
        let visible_rows = if paged { ((available - footer) / row).max(1.0) as usize } else { rows };
        let per_page = (visible_rows * columns).max(1);
        let pages = show.len().div_ceil(per_page).max(1);
        let page = self.s.stock_page.min(pages - 1);
        let width = self.stock_width(columns);
        let a = Area::new(8.0 * k, top, width, visible_rows as f32 * row + footer + 26.0 * k);
        self.plate(a);
        let wide = (a.w - 22.0 * k) / columns as f32;
        for (i, good) in show.into_iter().skip(page * per_page).take(per_page).enumerate() {
            let line = Area::new(a.x + 11.0 * k + (i % columns) as f32 * wide, a.y + 13.0 * k + (i / columns) as f32 * row, wide, row);
            let n = w.stock[good as usize];
            self.p.icon(good_icon(good), Area::new(line.x + 3.0 * k, line.y, 20.0 * k, 20.0 * k), 1.0);
            let c = if n == 0 { RED } else if n >= room { GOLD } else { INK };
            if columns == 1 {
                self.text(Font::Text, line.x + 28.0 * k, line.y + 1.0 * k, if n == 0 { PALE } else { INK }, good.name());
            }
            let count = format!("{}", n);
            self.text(Font::Text, line.x + wide - 4.0 * k - self.l.width(Font::Text, &count), line.y + 1.0 * k, c, &count);
            if self.hot(line) {
                self.late = Some((a.x + a.w + 6.0 * k, line.y, say!("{}: {} von {}", good.name(), n, room)));
            }
        }
        if pages > 1 {
            let y = a.y + a.h - 38.0 * k;
            let x = a.x + 11.0 * k;
            let button = 30.0 * k;
            self.button(Area::new(x, y, button, 25.0 * k), if page > 0 { Act::StockPage(page - 1) } else { Act::Nothing }, false, "<");
            self.centered(Font::Text, Area::new(x + button, y, a.w - 22.0 * k - 2.0 * button, 25.0 * k), INK, &format!("{} / {}", page + 1, pages));
            self.button(Area::new(a.x + a.w - 11.0 * k - button, y, button, 25.0 * k), if page + 1 < pages { Act::StockPage(page + 1) } else { Act::Nothing }, false, ">");
        }
        width
    }
    fn shown(&self) -> Vec<Good> {
        // What was only ever made elsewhere is of no interest here.
        let w = &self.s.world;
        let used = |g: Good| w.all().any(|(n, _)| w.recipe(n).as_ref().is_some_and(|r| r.takes.iter().chain(r.gives).any(|t| t.0 == g)));
        goods::ALL.into_iter().filter(|g| w.stock[*g as usize] > 0 || (w.made[*g as usize] > 0 && used(*g))).collect()
    }
    fn stock_width(&self, columns: usize) -> f32 {
        if columns == 2 {
            return 2.0 * (self.l.width(Font::Text, "0000") + 32.0 * self.k) + 22.0 * self.k;
        }
        let name = goods::ALL.iter().map(|g| self.l.width(Font::Text, g.name())).fold(0.0f32, f32::max);
        name + self.l.width(Font::Text, "0000") + 64.0 * self.k
    }

    pub(super) fn goal(&mut self, stock_width: f32) {
        let k = self.k;
        let Some((n, goal)) = goals::next(&self.s.world) else { return };
        // The chosen building needs room at the other side.
        let a = Area::new(14.0 * k + stock_width, self.head() + 8.0 * k, (self.width() - stock_width - 330.0 * k).clamp(200.0 * k, 300.0 * k), 0.0);
        // Measure first: the plate must lie below its text.
        let mut probe = Plates::new(self.p.size, k);
        let high = probe.block(self.l, Font::Small, [0.0; 2], a.w - 34.0 * k, INK, goal.text);
        let a = Area { h: high + self.high(Font::Text) + 28.0 * k, ..a };
        self.plate(a);
        let x = a.x + 18.0 * k;
        self.text(Font::Text, x, a.y + 12.0 * k, GOLD, &say!("{}. {}", n + 1, goal.title));
        self.p.block(self.l, Font::Small, [x, a.y + 14.0 * k + self.high(Font::Text)], a.w - 34.0 * k, INK, goal.text);
    }

    pub(super) fn toasts(&mut self) {
        let k = self.k;
        // Not above the name of a window, but beside its foot.
        let aside = self.s.window.is_some();
        let step = self.high(Font::Text) + 18.0 * k;
        let mut y = if aside { self.p.size[1] - 130.0 * k - step * self.s.toasts.len() as f32 } else if self.s.title { 24.0 * k } else { self.head() + 78.0 * k };
        for (text, c, left) in self.s.toasts.iter().rev() {
            let w = self.l.width(Font::Text, text) + 28.0 * k;
            let a = Area::new(if aside { 8.0 * k } else { (self.width() - w) / 2.0 }, y, w, self.high(Font::Text) + 12.0 * k);
            self.p.plate(a);
            self.text(Font::Text, a.x + 14.0 * k, a.y + 6.0 * k, [c[0], c[1], c[2], left.min(1.0)], text);
            y += a.h + 6.0 * k;
        }
    }
}
