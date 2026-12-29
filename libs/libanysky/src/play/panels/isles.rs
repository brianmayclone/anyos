//! The map of all isles, the ships between them and the way to the stars.

use super::*;

const TABS: [(&str, Window); 3] = [("Inseln", Window::Isles), ("Luftschiffe", Window::Ships), ("Raumfahrt", Window::Space)];
const DIM: Color = [0.48, 0.43, 0.36, 1.0];

impl Draw<'_> {
    pub(super) fn isles(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(720.0, 424.0, "Karte der Inseln", "");
        self.tabs(a, &TABS);
        let map = Area::new(a.x, a.y + 34.0 * k, a.w - 262.0 * k, a.h - 38.0 * k);
        self.p.fill(map, [0.03, 0.07, 0.08, 0.75]);
        self.p.frame(map, false);
        // Hundreds of metres around the middle of all places.
        let (mx, my) = (map.x + map.w / 2.0, map.y + map.h / 2.0);
        let step = ((map.w - 100.0 * k) / 124.0).min((map.h - 70.0 * k) / 100.0);
        let spot = |s: Site| [mx + (s.place().at[0] + 2) as f32 * step, my + (s.place().at[1] + 9) as f32 * step];
        for r in [30.0, 60.0] {
            let [x, y] = spot(Site::Home);
            for i in 0..36 {
                let at = |i: i32| { let t = i as f32 * core::f32::consts::TAU / 72.0; [x + cos(t) * r * step, y + sin(t) * r * step] };
                let (from, to) = (at(i * 2), at(i * 2 + 1));
                if [from, to].iter().all(|p| map.inner(6.0 * k).has(*p)) {
                    self.p.line(from, to, k, [0.25, 0.85, 0.58, 0.25]);
                }
            }
        }
        for s in w.ships.iter().flatten() {
            let [from, to] = s.ends.map(|e| spot(w.site_of(e)));
            self.p.line(from, to, 1.5 * k, [0.80, 0.60, 0.30, 0.45]);
        }
        for s in w.ships.iter().flatten().filter(|s| !s.new) {
            let t = if s.stands { 1.0 } else { s.way(w.now) };
            let (to, from) = (spot(w.site_of(s.ends[usize::from(s.at)])), spot(w.site_of(s.ends[usize::from(1 - s.at)])));
            self.p.dot([mix(from[0], to[0], t), mix(from[1], to[1], t)], 4.0 * k, GOLD);
        }
        for site in sites::ALL {
            let [x, y] = spot(site);
            let there = w.isle_at(site);
            let known = site.place().needs.is_none_or(|t| w.knows(t));
            let c = if there.is_some() { GREEN } else if known { GOLD } else { DIM };
            if let Some((since, until)) = w.settling[site as usize] {
                let t = (w.now - since) as f32 / (until - since).max(1) as f32;
                let home = spot(Site::Home);
                self.p.line(home, [x, y], k, [0.95, 0.76, 0.34, 0.4]);
                self.p.dot([mix(home[0], x, t), mix(home[1], y, t)], 5.0 * k, INK);
            }
            let wide = self.l.width(Font::Small, site.place().name);
            let area = Area::new(x - wide.max(34.0 * k) / 2.0 - 3.0 * k, y - 16.0 * k, wide.max(34.0 * k) + 6.0 * k, 44.0 * k);
            let chosen = self.s.place == site;
            if chosen || self.hot(area) {
                self.p.dot([x, y], 17.0 * k, [0.98, 0.76, 0.34, if chosen { 0.30 } else { 0.16 }]);
            }
            self.p.piece(if there.is_some() { Part::Green } else { Part::Amber }, [x, y], if known { 1.0 } else { 0.35 });
            if there == Some(w.here) {
                self.p.piece(Part::Small, [x, y - 1.0 * k], 0.8);
                self.p.piece(Part::Green, [x, y], 1.0);
            }
            let left = (x - wide / 2.0).clamp(map.x + 6.0 * k, map.x + map.w - wide - 6.0 * k);
            self.text(Font::Small, left, y + 13.0 * k, c, site.place().name);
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
            self.text(Font::Text, a.x, y, INK, &format!("{people} Bewohner, {count} Gebäude"));
            y += line;
            let mut most: Vec<(i32, Good)> = goods::ALL.into_iter().map(|g| (w.stock_of(there)[g as usize], g)).filter(|t| t.0 > 0).collect();
            most.sort_unstable_by(|a, b| b.cmp(a));
            let rows = ((bottom.y - y - 8.0 * k) / line) as usize;
            for (n, good) in most.into_iter().take(rows.min(7)) {
                self.p.icon(good_icon(good), Area::new(a.x, y - 2.0 * k, 20.0 * k, 20.0 * k), 1.0);
                self.text(Font::Text, a.x + 26.0 * k, y, INK, good.name());
                let count = format!("{n}");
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
            self.text(Font::Text, a.x, y, GREEN, &format!("Siedler landen in {}", clock(until.saturating_sub(w.now))));
            return;
        }
        if site == Site::Orbit {
            self.p.block(self.l, Font::Text, [a.x, y], a.w, PALE, "Die Station fliegt mit einer Rakete hinauf. Siehe Raumfahrt.");
            return;
        }
        self.text(Font::Text, a.x, y, PALE, &format!("{} Kilometer entfernt", w.site.far(site) / 10));
        y += line;
        if let Some(t) = p.needs.filter(|t| !w.knows(*t)) {
            self.text(Font::Text, a.x, y, RED, &format!("Erst erforschen: {}", TOPICS[t as usize].name));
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

    pub(super) fn ships(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(720.0, 424.0, "Luftschiffe", "");
        self.tabs(a, &TABS);
        let left = Area::new(a.x, a.y + 34.0 * k, 262.0 * k, a.h - 34.0 * k);
        const PAGE: usize = 5;
        let list: Vec<u16> = (0..w.ships.len() as u16).filter(|n| w.ship(*n).is_some()).collect();
        let row = 40.0 * k;
        let page = self.pages(Area::new(left.x, left.y, left.w, row * PAGE as f32 + 22.0 * k), list.len().div_ceil(PAGE));
        if list.is_empty() {
            self.p.block(self.l, Font::Text, [left.x, left.y + 4.0 * k], left.w, PALE, "Noch fliegt nichts unter deiner Flagge. Baue unten ein Schiff für eine Linie zu einer anderen Insel.");
        }
        for (i, n) in list.into_iter().skip(page * PAGE).take(PAGE).enumerate() {
            let Some(s) = w.ship(n) else { continue };
            let c = Area::new(left.x, left.y + i as f32 * row, left.w, row - 4.0 * k);
            let hot = self.hot(c);
            self.p.button(c, hot, self.s.ship == Some(n));
            let on = self.s.ship == Some(n);
            let (ink, pale) = if on { ([0.10, 0.06, 0.03, 1.0], [0.24, 0.15, 0.07, 1.0]) } else { (INK, PALE) };
            self.text(Font::Text, c.x + 10.0 * k, c.y + 3.0 * k, ink, &format!("{} {}", s.class.design().name, n + 1));
            let [one, two] = s.ends.map(|e| w.site_of(e).place().name);
            self.text(Font::Small, c.x + 10.0 * k, c.y + 19.0 * k, pale, &format!("{one} – {two}"));
            self.spots.push((c, Act::Ship(n)));
        }
        self.new_ship(Area::new(left.x, left.y + row * PAGE as f32 + 28.0 * k, left.w, left.h - row * PAGE as f32 - 28.0 * k));
        let right = Area::new(left.x + left.w + 16.0 * k, left.y, a.w - left.w - 16.0 * k, left.h);
        if let Some((n, s)) = self.s.ship.and_then(|n| Some((n, w.ship(n)?))) {
            self.ship(right, n, s);
        }
    }

    /// Ships that can be built here for a line to the place chosen on the map.
    fn new_ship(&mut self, a: Area) {
        let k = self.k;
        let w = &self.s.world;
        // The chosen place, or the next one there is.
        let others: Vec<u8> = (0..w.isles.len() as u8).filter(|i| *i != w.here).collect();
        let Some(&first) = others.first() else {
            self.p.block(self.l, Font::Text, [a.x, a.y], a.w, PALE, Refused::NoIsle.text());
            return;
        };
        let at = w.isle_at(self.s.place).and_then(|k| others.iter().position(|o| *o == k)).unwrap_or(0);
        let to = others.get(at).copied().unwrap_or(first);
        let next = others[(at + 1) % others.len()];
        self.text(Font::Text, a.x, a.y + 3.0 * k, GOLD, "Neue Linie nach");
        let x = a.x + 112.0 * k;
        self.button(Area::new(x, a.y, a.w - 112.0 * k, 24.0 * k), Act::Place(w.site_of(next)), false, w.site_of(to).place().name);
        let mut hint = None;
        for (i, class) in ships::CLASSES.into_iter().enumerate() {
            let d = class.design();
            let c = Area::new(a.x + (i % 2) as f32 * (a.w / 2.0 + 2.0 * k), a.y + 30.0 * k + (i / 2) as f32 * 28.0 * k, a.w / 2.0 - 2.0 * k, 25.0 * k);
            let why = w.can_order_ship(class, to);
            self.button(c, Act::Do(Command::Ship { class, to }), why.is_ok(), d.name);
            if self.hot(c) {
                hint = Some((class, why));
            }
        }
        let y = a.y + 90.0 * k;
        match hint {
            Some((class, why)) => {
                let d = class.design();
                self.text(Font::Small, a.x, y, INK, &format!("{}, {} {}", d.text, d.space, if class == Class::Liner { "Frachtplätze" } else { "Waren" }));
                self.cost(a.x, y + 17.0 * k, d.crowns, d.goods, false);
                if let Err(why) = why {
                    self.text(Font::Small, a.x, y + 38.0 * k, RED, why.text());
                }
            }
            None => { self.p.block(self.l, Font::Small, [a.x, y], a.w, PALE, "Zeige auf ein Schiff, um Preis und Laderaum zu sehen."); }
        }
    }

    /// One ship and what it carries in which direction.
    fn ship(&mut self, a: Area, n: u16, s: &ships::Ship) {
        let k = self.k;
        let w = &self.s.world;
        let d = s.class.design();
        let [one, two] = s.ends.map(|e| w.site_of(e).place().name);
        let state = if s.new { format!("Auf der Helling, noch {}", clock(s.until.saturating_sub(w.now))) } else if s.stands { format!("Lädt: {}", if s.at == 0 { one } else { two }) } else { format!("Unterwegs nach {}, {}", if s.at == 0 { one } else { two }, clock(s.until.saturating_sub(w.now))) };
        self.text(Font::Text, a.x, a.y, INK, &state);
        self.text(Font::Small, a.x, a.y + 18.0 * k, PALE, &format!("{} von {} an Bord, {} Fahrten, braucht {} {} je Fahrt", s.count(), s.space(), s.trips, d.fuel.1, d.fuel.0.name()));
        let cw = a.w / 3.0;
        for (i, good) in goods::ALL.into_iter().enumerate() {
            let way = s.cargo[good as usize];
            let c = Area::new(a.x + (i % 3) as f32 * cw, a.y + 40.0 * k + (i / 3) as f32 * 29.0 * k, cw - 4.0 * k, 27.0 * k);
            let hot = self.hot(c);
            self.p.button(c, hot, way > 0);
            self.p.icon(good_icon(good), Area::new(c.x + 6.0 * k, c.y + 4.0 * k, 19.0 * k, 19.0 * k), if way > 0 { 1.0 } else { 0.7 });
            let ink = if way > 0 { [0.10, 0.06, 0.03, 1.0] } else { PALE };
            self.text(Font::Small, c.x + 28.0 * k, c.y + 6.0 * k, ink, good.name());
            if way > 0 {
                let arrow = if way == 1 { "→" } else { "←" };
                self.text(Font::Text, c.x + c.w - 20.0 * k, c.y + 4.0 * k, ink, arrow);
            }
            if hot {
                let text = match way { 1 => format!("{}: {one} → {two}", good.name()), 2 => format!("{}: {two} → {one}", good.name()), _ => format!("{} bleibt an Land. Klicken ändert es.", good.name()) };
                let wide = self.l.width(Font::Text, &text) + 28.0 * k;
                self.late = Some((c.x.min(self.width() - wide), c.y + 30.0 * k, text));
            }
            self.spots.push((c, Act::Do(Command::Cargo { ship: n, good, way: (way + 1) % 3 })));
        }
        let y = a.y + a.h - 58.0 * k;
        self.text(Font::Small, a.x, y, PALE, &format!("→ nach {two}    ← nach {one}"));
        let half = a.w / 2.0;
        let by = Area::new(a.x, a.y + a.h - 28.0 * k, half - 4.0 * k, 26.0 * k);
        if let Some((crowns, goods)) = s.better() {
            self.button(by, Act::Do(Command::Improve { ship: n }), false, &format!("Ausbauen auf Stufe {}", s.level + 2));
            if self.hot(by) {
                let [(g, m), (h, l)] = goods;
                self.late = Some((by.x, by.y - 34.0 * k, format!("{} Kronen, {m} {}, {l} {}: schneller, ein Viertel mehr Raum", number(crowns), g.name(), h.name())));
            }
        } else {
            self.centered(Font::Text, by, GREEN, "Voll ausgebaut");
        }
        self.button(Area::new(a.x + half, by.y, half - 4.0 * k, 26.0 * k), Act::Do(Command::SellShip { ship: n }), false, "Abwracken, alles zurück");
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
            let title = if flown > 1 { format!("{}, {flown} Flüge", p.name) } else { String::from(p.name) };
            self.text(Font::Title, x, c.y + 8.0 * k, if flown > 0 { GREEN } else { GOLD }, &title);
            self.p.block(self.l, Font::Small, [x, c.y + 32.0 * k], c.w - 170.0 * k, INK, p.text);
            let b = Area::new(c.x + c.w - 140.0 * k, c.y + 14.0 * k, 126.0 * k, 28.0 * k);
            if let Some((since, until)) = w.flights[m as usize] {
                self.p.bar(Area::new(b.x, b.y + 8.0 * k, b.w, 10.0 * k), (w.now - since) as f32 / (until - since).max(1) as f32, GREEN);
                self.text(Font::Small, b.x, b.y + 26.0 * k, PALE, &format!("noch {}", clock(until.saturating_sub(w.now))));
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
                    self.late = Some((at, c.y + c.h - 60.0 * k, format!("{n} {}, vorhanden: {}", good.name(), w.stock[*good as usize])));
                }
                at += wide + 10.0 * k;
            }
            if p.crew > 0 {
                let there = w.settlers(4);
                self.text(Font::Text, at + 4.0 * k, c.y + c.h - 27.0 * k, if there < p.crew { RED } else { INK }, &format!("{there} von {} Orbitalisten", p.crew));
            }
        }
    }
}
