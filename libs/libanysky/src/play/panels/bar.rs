//! Numbers above, the stock at the left and what to do next.

use super::*;

impl Draw<'_> {
    pub(super) fn top(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let h = 46.0 * k;
        // In narrow windows the buttons get a row of their own.
        let below = self.narrow();
        let bar = Area::new(-8.0 * k, -12.0 * k, self.width() + 16.0 * k, h + 14.0 * k);
        self.p.fill(Area::new(0.0, h + 2.0 * k, self.width(), 4.0 * k), [0.0, 0.0, 0.0, 0.35]);
        self.p.iron(bar);
        self.p.frame(bar, false);
        self.spots.push((bar, Act::Nothing));
        let mut x = 12.0 * k;
        let (y1, y2) = (6.0 * k, 22.0 * k);
        let mut pair = |d: &mut Self, name: &str, value: &str, c: Color, least: f32| {
            let a = d.text(Font::Small, x, y1, PALE, name);
            let b = d.text(Font::Text, x, y2, c, value);
            x += a.max(b).max(least * k) + 16.0 * k;
        };
        pair(self, "Kronen", &number(w.crowns), GOLD, 52.0);
        for (level, name) in LEVELS.iter().enumerate() {
            let (people, jobs) = (w.people(level as u8 + 1), w.jobs(level as u8));
            if level > 0 && people == 0 && jobs == 0 {
                continue;
            }
            pair(self, name, &format!("{people} / {jobs}"), if people < jobs { RED } else { INK }, 54.0);
        }
        let (tons, most) = w.weight();
        let sum = |power: bool| w.nets.iter().filter(|n| n.power == power).fold((0, 0), |a, n| (a.0 + n.supply, a.1 + n.demand));
        for (name, (supply, demand)) in [("Dampf", sum(false)), ("Strom", sum(true)), ("Last", (most, tons))] {
            if supply == 0 && demand == 0 {
                continue;
            }
            let r = 16.0 * k;
            let short = demand > supply;
            self.p.gauge([x + r, 22.0 * k], r, demand as f32 / supply.max(1) as f32 * 0.8, short);
            let unit = if name == "Last" { "t" } else { "kW" };
            let a = self.text(Font::Small, x + 2.4 * r, y1, PALE, name);
            let b = self.text(Font::Text, x + 2.4 * r, y2, if short { RED } else { INK }, &format!("{demand} / {supply} {unit}"));
            x += 2.4 * r + a.max(b) + 16.0 * k;
        }

        self.ornaments(x, h);
        let by = if below { h + 8.0 * k } else { 8.0 * k };
        let mut x = self.width() - 10.0 * k;
        let bh = 28.0 * k;
        let mut right = |d: &mut Self, text: &str, act: Act, on: bool| {
            let w = d.l.width(Font::Text, text) + 16.0 * k;
            x -= w;
            d.button(Area::new(x, by, w, bh), act, on, text);
            x -= 5.0 * k;
        };
        right(self, "?", Act::Open(Window::Help), self.s.window == Some(Window::Help));
        right(self, "Signal", Act::View, self.s.signal);
        right(self, "Handel", Act::Open(Window::Trade), self.s.window == Some(Window::Trade));
        right(self, "Forschung", Act::Open(Window::Research), self.s.window == Some(Window::Research));
        for (n, name) in [(4, "×4"), (2, "×2"), (1, "×1"), (0, "II")] {
            right(self, name, Act::Speed(n), self.s.speed == n);
        }
        // Weather and storm warning below the bar.
        let now = w.now;
        let (begin, end, strength) = weather::next_storm(w.seed, now);
        let name = ["", "Schwacher Sturm", "Sturm", "Schwerer Sturm"][strength as usize & 3];
        let (text, c) = if now >= begin && now < end { (format!("{name}: noch {}", clock(end - now)), RED) } else if begin - now < 180_000 { (format!("{name} in {}", clock(begin - now)), GOLD) } else {
            let day = now / weather::DAY + 1;
            (format!("Tag {day}, {}, Wind {} kW", if weather::sun(now) > 0 { "hell" } else { "Nacht" }, weather::wind(w.seed, now)), INK)
        };
        let wide = self.l.width(Font::Small, &text) + 20.0 * k;
        let a = Area::new(self.width() - wide - 8.0 * k, if below { by + bh } else { h } + 6.0 * k, wide, self.high(Font::Small) + 10.0 * k);
        self.plate(a);
        self.text(Font::Small, a.x + 10.0 * k, a.y + 5.0 * k, c, &text);
        if self.s.show_fps {
            self.text(Font::Small, a.x, a.y + a.h + 4.0 * k, INK, &format!("{:.0} FPS", self.s.fps));
        }
    }

    /// Works between the numbers and the buttons, as far as there is room.
    pub(super) fn ornaments(&mut self, left: f32, h: f32) {
        let k = self.k;
        let right = self.width() - if self.narrow() { 6.0 } else { 408.0 } * k;
        let (mid, y) = ((left + right) / 2.0, h / 2.0 - 1.0 * k);
        if right - left > 120.0 * k {
            self.p.piece(Part::Tube, [mid, y], 1.0);
        }
        if right - left > 230.0 * k {
            for (x, dy, part) in [(-78.0, 3.0, Part::Small), (78.0, 3.0, Part::Small), (-50.0, 0.0, Part::Screw), (50.0, 0.0, Part::Screw)] {
                self.p.piece(part, [mid + x * k, y + dy * k], 0.9);
            }
        }
    }

    pub(super) fn stock(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let show: Vec<Good> = goods::ALL.into_iter().filter(|g| w.stock[*g as usize] > 0 || w.made[*g as usize] > 0).collect();
        let row = 22.0 * k;
        let a = Area::new(8.0 * k, 54.0 * k, self.stock_width(), row * show.len() as f32 + 26.0 * k);
        self.plate(a);
        let room = w.room();
        for (i, good) in show.into_iter().enumerate() {
            let y = a.y + 13.0 * k + i as f32 * row;
            let n = w.stock[good as usize];
            self.p.icon(good_icon(good), Area::new(a.x + 14.0 * k, y, 20.0 * k, 20.0 * k), 1.0);
            let c = if n == 0 { RED } else if n >= room { GOLD } else { INK };
            self.text(Font::Text, a.x + 39.0 * k, y + 1.0 * k, if n == 0 { PALE } else { INK }, good.name());
            let count = format!("{n}");
            let wide = self.l.width(Font::Text, &count);
            self.text(Font::Text, a.x + a.w - 15.0 * k - wide, y + 1.0 * k, c, &count);
            let line = Area::new(a.x, y, a.w, row);
            if self.hot(line) {
                let text = format!("{}: {n} von {room}", good.name());
                self.hint(a.x + a.w + 6.0 * k, y, &text);
            }
        }
    }

    /// Wide enough for every name and a number beside it.
    pub(super) fn stock_width(&self) -> f32 {
        let name = goods::ALL.iter().map(|g| self.l.width(Font::Text, g.name())).fold(0.0f32, f32::max);
        name + self.l.width(Font::Text, "0000") + 64.0 * self.k
    }

    pub(super) fn goal(&mut self) {
        let k = self.k;
        let Some((n, goal)) = goals::next(&self.s.world) else { return };
        // In narrow windows the buttons are beside it.
        let a = Area::new(14.0 * k + self.stock_width(), 54.0 * k, if self.narrow() { 192.0 } else { 300.0 } * k, 0.0);
        // Measure first: the plate must lie below its text.
        let mut probe = Plates::new(self.p.size, k);
        let high = probe.block(self.l, Font::Small, [0.0; 2], a.w - 34.0 * k, INK, goal.text);
        let a = Area { h: high + self.high(Font::Text) + 28.0 * k, ..a };
        self.plate(a);
        let x = a.x + 18.0 * k;
        self.text(Font::Text, x, a.y + 12.0 * k, GOLD, &format!("{}. {}", n + 1, goal.title));
        self.p.block(self.l, Font::Small, [x, a.y + 14.0 * k + self.high(Font::Text)], a.w - 34.0 * k, INK, goal.text);
    }

    pub(super) fn toasts(&mut self) {
        let k = self.k;
        let mut y = 124.0 * k;
        for (text, c, left) in self.s.toasts.iter().rev() {
            let w = self.l.width(Font::Text, text) + 28.0 * k;
            let a = Area::new((self.width() - w) / 2.0, y, w, self.high(Font::Text) + 12.0 * k);
            self.p.plate(a);
            self.text(Font::Text, a.x + 14.0 * k, a.y + 6.0 * k, [c[0], c[1], c[2], left.min(1.0)], text);
            y += a.h + 6.0 * k;
        }
    }
}
