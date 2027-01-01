//! The map of all isles and the way to the stars.

use super::*;
use crate::view::chart::Chart;

pub(super) const TABS: [(&str, Window); 3] = [("Inseln", Window::Isles), ("Luftschiffe", Window::Ships), ("Raumfahrt", Window::Space)];
const MUTED: Color = [0.81, 0.77, 0.65, 1.0];

impl Draw<'_> {
    pub(super) fn isles(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(720.0, 424.0, "Karte der Inseln", "");
        self.tabs(a, &TABS);
        let map = Area::new(a.x, a.y + 34.0 * k, a.w - 262.0 * k, a.h - 38.0 * k);
        let chart = Chart::new(map, k);
        chart.draw(self.p, w);
        let spot = |site| chart.spot(site);
        for s in w.ships.iter().flatten() {
            let [from, to] = s.ends.map(|e| spot(w.site_of(e)));
            self.p.line([from[0] + k, from[1] + k], [to[0] + k, to[1] + k], 2.0 * k, [0.21, 0.12, 0.06, 0.35]);
            self.p.line(from, to, 1.8 * k, [0.34, 0.22, 0.12, 1.0]);
            self.p.line(from, to, 0.65 * k, [0.79, 0.60, 0.35, 1.0]);
        }
        for s in w.ships.iter().flatten().filter(|s| !s.new) {
            let t = if s.stands { 1.0 } else { s.way(w.now) };
            let (to, from) = (spot(w.site_of(s.ends[usize::from(s.at)])), spot(w.site_of(s.ends[usize::from(1 - s.at)])));
            let [x, y] = [mix(from[0], to[0], t), mix(from[1], to[1], t)];
            self.p.part(Part::Amber, Area::new(x - 4.0 * k, y - 4.0 * k, 8.0 * k, 8.0 * k), 1.0);
        }
        for site in sites::ALL.into_iter().filter(|s| w.sighted(*s)) {
            let [x, y] = spot(site);
            let there = w.isle_at(site);
            let known = site.place().needs.is_none_or(|t| w.knows(t));
            let c = if there.is_some() { GREEN } else if known { GOLD } else { MUTED };
            if let Some((since, until)) = w.settling[site as usize] {
                let t = (w.now - since) as f32 / (until - since).max(1) as f32;
                let home = spot(Site::Home);
                self.p.line(home, [x, y], k, [0.46, 0.26, 0.10, 0.75]);
                let party = [mix(home[0], x, t), mix(home[1], y, t)];
                self.p.dot(party, 4.7 * k, [0.29, 0.18, 0.09, 1.0]);
                self.p.dot(party, 3.4 * k, INK);
            }
            let name = site.place().name;
            let wide = self.l.width(Font::Small, name);
            let margin = map.x + 9.0 * k;
            let left = (x - wide / 2.0).clamp(margin, (map.x + map.w - wide - 9.0 * k).max(margin));
            let body = chart.target(site, k);
            let top = y + 8.0 * k;
            let hit_left = (left - 3.0 * k).min(body.x);
            let hit_right = (left + wide + 3.0 * k).max(body.x + body.w);
            let bottom = (top + self.high(Font::Small) + 3.0 * k).max(body.y + body.h);
            let area = Area::new(hit_left, body.y, hit_right - hit_left, bottom - body.y);
            let chosen = self.s.place == site;
            if site == Site::Orbit {
                chart.dock(self.p);
            }
            if site == Site::Home || there == Some(w.here) {
                let side = if there == Some(w.here) { 32.0 } else { 23.0 } * k;
                self.p.part(Part::Small, Area::new(x - side / 2.0, y - side / 2.0, side, side), 0.91);
            }
            if chosen || self.hot(area) {
                // The bright brass collar follows the selection, independently of the gear at our port.
                self.p.dot([x, y], 8.0 * k, [0.30, 0.18, 0.07, 1.0]);
                self.p.dot([x, y], 7.2 * k, if chosen { GOLD } else { PALE });
            }
            self.p.piece(if there.is_some() { Part::Green } else { Part::Amber }, [x, y], if known { 1.0 } else { 0.58 });
            self.p.chart_label(self.l, [left, top], wide, c, name);
            self.spots.push((area, Act::Place(site)));
        }
        self.place(Area::new(map.x + map.w + 14.0 * k, map.y, 248.0 * k, map.h));
    }

    /// What is known about the chosen place.
    fn place(&mut self, a: Area) {
        let k = self.k;
        let w = &self.s.world;
        let site = self.s.place;
        let p = site.place();
        let line = self.high(Font::Text) + 6.0 * k;
        self.text(Font::Title, a.x, a.y, GOLD, p.name);
        let mut y = a.y + 28.0 * k;
        y += self.p.block(self.l, Font::Text, [a.x, y], a.w, INK, p.text) + 10.0 * k;
        let bottom = Area::new(a.x, a.y + a.h - 30.0 * k, a.w, 28.0 * k);
        if let Some(there) = w.isle_at(site) {
            let count = w.buildings_of(there).count();
            let people: u32 = w.buildings_of(there).filter(|b| b.kind == Kind::House).map(|b| u32::from(b.people)).sum();
            self.text(Font::Text, a.x, y, INK, &say!("{} Bewohner, {} Gebäude", people, count));
            y += line;
            let mut most: Vec<(i32, Good)> = goods::ALL.into_iter().map(|g| (w.stock_of(there)[g as usize], g)).filter(|t| t.0 > 0).collect();
            most.sort_unstable_by(|a, b| b.cmp(a));
            let rows = ((bottom.y - y - 8.0 * k) / line) as usize;
            for (n, good) in most.into_iter().take(rows.min(7)) {
                self.p.icon(good_icon(good), Area::new(a.x, y - 2.0 * k, 20.0 * k, 20.0 * k), 1.0);
                self.text(Font::Text, a.x + 26.0 * k, y, INK, good.name());
                let count = format!("{}", n);
                self.text(Font::Text, a.x + 190.0 * k - self.l.width(Font::Text, &count), y, PALE, &count);
                y += line;
            }
            if there == w.here {
                self.centered(Font::Text, bottom, GREEN, "Hier bist du gerade");
            } else {
                self.button(bottom, Act::Visit(there), true, "Hinfliegen");
            }
            return;
        }
        if let Some((_, until)) = w.settling[site as usize] {
            self.text(Font::Text, a.x, y, GREEN, &say!("Siedler landen in {}", clock(until.saturating_sub(w.now))));
            return;
        }
        if site == Site::Orbit {
            self.p.block(self.l, Font::Text, [a.x, y], a.w, PALE, "Die Station fliegt mit einer Rakete hinauf. Siehe Raumfahrt.");
            return;
        }
        self.text(Font::Text, a.x, y, PALE, &say!("{} Kilometer entfernt", w.site.far(site) / 10));
        y += line;
        if let Some(t) = p.needs.filter(|t| !w.knows(*t)) {
            self.text(Font::Text, a.x, y, RED, &say!("Erst erforschen: {}", TOPICS[t as usize].name));
            return;
        }
        self.cost(a.x, y, p.crowns, p.goods, false);
        y += line;
        let why = w.can_found(site);
        if let Err(why) = why {
            self.p.block(self.l, Font::Text, [a.x, y], a.w, PALE, why.text());
        }
        self.deed(bottom, Act::Do(Command::Found(site)), why, "Siedler schicken");
    }

    pub(super) fn space(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(720.0, 424.0, "Raumfahrt", "");
        self.tabs(a, &TABS);
        let row = 96.0 * k;
        for (i, m) in space::ALL.into_iter().enumerate() {
            let p = m.plan();
            let c = Area::new(a.x, a.y + 36.0 * k + i as f32 * row, a.w, row - 6.0 * k);
            self.p.fill(c, [0.03, 0.07, 0.08, 0.55]);
            self.p.frame(c, false);
            let x = c.x + 14.0 * k;
            let flown = w.flown[m as usize];
            let title = if flown > 1 { say!("{}, {} Flüge", p.name, flown) } else { String::from(p.name) };
            self.text(Font::Title, x, c.y + 8.0 * k, if flown > 0 { GREEN } else { GOLD }, &title);
            let text = if m == Mission::Asteroid && w.observatory.course && w.flights[m as usize].is_none() {
                "Kurs der Sternwarte bereit. Der nächste Flug bringt 24 Iridium in 18 Minuten."
            } else { p.text };
            self.p.block(self.l, Font::Small, [x, c.y + 32.0 * k], c.w - 170.0 * k, INK, text);
            let b = Area::new(c.x + c.w - 140.0 * k, c.y + 14.0 * k, 126.0 * k, 28.0 * k);
            if let Some((since, until)) = w.flights[m as usize] {
                self.p.bar(Area::new(b.x, b.y + 8.0 * k, b.w, 10.0 * k), (w.now - since) as f32 / (until - since).max(1) as f32, GREEN);
                self.text(Font::Small, b.x, b.y + 26.0 * k, PALE, &say!("noch {}", clock(until.saturating_sub(w.now))));
            } else if flown > 0 && m != Mission::Asteroid {
                self.centered(Font::Text, b, GREEN, "Erfüllt");
            } else {
                self.deed(b, Act::Do(Command::Launch(m)), w.can_launch(m), "Starten");
            }
            // Costs of the last one are long, so they have a row of their own.
            let mut at = x;
            for (good, n) in p.goods {
                let c2 = if w.stock[*good as usize] < i32::from(*n) { RED } else { INK };
                let wide = self.good(at, c.y + c.h - 27.0 * k, *good, *n, c2, false);
                if self.hot(Area::new(at, c.y + c.h - 30.0 * k, wide, 24.0 * k)) {
                    self.late = Some((at, c.y + c.h - 60.0 * k, say!("{} {}, vorhanden: {}", n, good.name(), w.stock[*good as usize])));
                }
                at += wide + 10.0 * k;
            }
            if p.crew > 0 {
                let there = w.settlers(4);
                self.text(Font::Text, at + 4.0 * k, c.y + c.h - 27.0 * k, if there < p.crew { RED } else { INK }, &say!("{} von {} Orbitalisten", there, p.crew));
            }
        }
    }
}
