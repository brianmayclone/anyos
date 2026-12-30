//! The airships: those there are, those that can be built, and one of them in
//! detail.

use super::isles::TABS;
use super::*;
use crate::rules::errands::SIGHT;
use crate::rules::ships::{CRESTS, PAINTS};
use crate::view::plates::kind_icon;

impl Draw<'_> {
    pub(super) fn ships(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(720.0, 424.0, "Luftschiffe", "");
        self.tabs(a, &TABS);
        let left = Area::new(a.x, a.y + 34.0 * k, 262.0 * k, a.h - 34.0 * k);
        const PAGE: usize = 4;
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
            self.text(Font::Text, c.x + 10.0 * k, c.y + 3.0 * k, ink, &self.ship_name(n));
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
        let y = a.y + 118.0 * k;
        match hint {
            Some((class, why)) => {
                let d = class.design();
                self.text(Font::Small, a.x, y, INK, &if d.space > 0 { format!("{}, {} {}", d.text, d.space, if class == Class::Liner { "Frachtplätze" } else { "Waren" }) } else { String::from(d.text) });
                self.cost(a.x, y + 17.0 * k, d.crowns, d.goods, false);
                if let Err(why) = why {
                    self.text(Font::Small, a.x, y + 38.0 * k, RED, why.text());
                }
            }
            None => { self.p.block(self.l, Font::Small, [a.x, y], a.w, PALE, "Zeige auf ein Schiff, um Preis und Laderaum zu sehen."); }
        }
    }

    fn ship_name(&self, n: u16) -> String {
        self.s.world.ship(n).map_or_else(String::new, |s| if s.name.is_empty() { format!("{} {}", s.class.design().name, n + 1) } else { s.name.clone() })
    }

    /// Name, colour and crest of a ship in one row.
    fn dress(&mut self, a: Area, n: u16, s: &ships::Ship) {
        const PAINT: [&str; PAINTS as usize] = ["Kupfer", "Rost", "Eisen", "Bronze", "Rot", "Blau", "Grün", "Schwarz"];
        const CREST: [&str; CRESTS as usize] = ["ohne", "Zahnrad", "Stern", "Blitz", "Anker", "Sonne", "Flügel", "Auge"];
        let k = self.k;
        let third = a.w / 3.0;
        self.button(Area { w: third - 4.0 * k, ..a }, Act::Christen(n), false, "Name ändern");
        let paint = Act::Do(Command::Dress { ship: n, paint: (s.paint + 1) % PAINTS, crest: s.crest });
        self.button(Area { x: a.x + third, w: third - 4.0 * k, ..a }, paint, false, &format!("Rumpf: {}", PAINT[usize::from(s.paint % PAINTS)]));
        let crest = Act::Do(Command::Dress { ship: n, paint: s.paint, crest: (s.crest + 1) % CRESTS });
        self.button(Area { x: a.x + 2.0 * third, w: third - 4.0 * k, ..a }, crest, false, &format!("Wappen: {}", CREST[usize::from(s.crest % CRESTS)]));
    }

    /// What a crane ship or a research ship does, where others have their list.
    fn errand(&mut self, a: Area, n: u16, s: &ships::Ship) {
        let k = self.k;
        let w = &self.s.world;
        let there = w.site_of(s.ends[usize::from(1 - s.at)]).place().name;
        let mut y = a.y;
        if s.class == Class::Scout {
            for text in [
                String::from("Pendelt zwischen den beiden Inseln und misst dabei den Himmel. Jede Messung verkürzt die laufende Forschung um 15 Sekunden, im Sturm um bis zu 90."),
                format!("Messungen bisher: {}. Jede dritte führt zu einem Wrack mit brauchbarer Ladung.", w.soundings),
                if w.soundings < SIGHT { format!("Die Instrumente zeigen etwas im Norden. Noch {} Messungen, dann ist der Ort bestimmt.", SIGHT - w.soundings) } else { String::from("Die Wrackinsel ist auf der Karte eingetragen.") },
            ] {
                y += self.p.block(self.l, Font::Text, [a.x, y], a.w, INK, &text) + 10.0 * k;
            }
            return;
        }
        let Some(kit) = s.kit else {
            y += self.p.block(self.l, Font::Text, [a.x, y], a.w, INK, "Die Haken sind leer. Wähle auf der Insel, an der das Schiff liegt, ein Gebäude. In seinem Fenster steht dann »Verladen«. Bewohner ziehen mit um, die Ausbaustufe bleibt.") + 12.0 * k;
            if s.stands && !s.new {
                self.button(Area::new(a.x, y, 260.0 * k, 26.0 * k), Act::Do(Command::Send { ship: n }), false, &format!("Leer fliegen: {there}"));
            }
            return;
        };
        self.p.icon(kind_icon(kit.kind), Area::new(a.x, y, 64.0 * k, 64.0 * k), 1.0);
        self.text(Font::Title, a.x + 76.0 * k, y + 8.0 * k, GOLD, kit.kind.spec().name);
        let text = if kit.people > 0 { format!("Mit {} Bewohnern an Bord", kit.people) } else { String::from("Hängt an vier Seilen unter dem Schiff") };
        self.text(Font::Text, a.x + 76.0 * k, y + 36.0 * k, INK, &text);
        y += 78.0 * k;
        if !s.stands {
            self.text(Font::Text, a.x, y, PALE, "Nach der Ankunft kannst du es absetzen.");
        } else if s.berth() == w.here {
            self.button(Area::new(a.x, y, 200.0 * k, 28.0 * k), Act::Pick(Tool::Unload(n, kit.kind)), true, "Platz aussuchen");
            self.button(Area::new(a.x + 206.0 * k, y, a.w - 206.0 * k, 28.0 * k), Act::Do(Command::Send { ship: n }), false, &format!("Weiter: {there}"));
        } else {
            self.button(Area::new(a.x, y, 260.0 * k, 28.0 * k), Act::Visit(s.berth()), true, &format!("Hinfliegen: {}", w.site_of(s.berth()).place().name));
        }
    }

    /// One ship and what it carries in which direction.
    fn ship(&mut self, a: Area, n: u16, s: &ships::Ship) {
        let k = self.k;
        let w = &self.s.world;
        let d = s.class.design();
        let [one, two] = s.ends.map(|e| w.site_of(e).place().name);
        let state = if s.new { format!("Auf der Helling, noch {}", clock(s.until.saturating_sub(w.now))) } else if s.stands { format!("{}: {}", if s.class == Class::Crane { "Wartet" } else { "Lädt" }, if s.at == 0 { one } else { two }) } else { format!("Unterwegs nach {}, {}", if s.at == 0 { one } else { two }, clock(s.until.saturating_sub(w.now))) };
        self.text(Font::Text, a.x, a.y, INK, &state);
        self.text(Font::Small, a.x, a.y + 18.0 * k, PALE, &if s.class.carries() { format!("{} von {} an Bord, {} Fahrten, braucht {} {} je Fahrt", s.count(), s.space(), s.trips, d.fuel.1, d.fuel.0.name()) } else { format!("{} Fahrten, braucht {} {} je Fahrt", s.trips, d.fuel.1, d.fuel.0.name()) });
        if !s.class.carries() {
            self.errand(Area::new(a.x, a.y + 46.0 * k, a.w, a.h - 110.0 * k), n, s);
        }
        let cw = a.w / 3.0;
        for (i, good) in goods::ALL.into_iter().enumerate().filter(|_| s.class.carries()) {
            let way = s.cargo[good as usize];
            let c = Area::new(a.x + (i % 3) as f32 * cw, a.y + 38.0 * k + (i / 3) as f32 * 27.0 * k, cw - 4.0 * k, 25.0 * k);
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
        let y = a.y + a.h - 80.0 * k;
        self.dress(Area::new(a.x, a.y + a.h - 58.0 * k, a.w, 26.0 * k), n, s);
        if s.class.carries() {
            self.text(Font::Small, a.x, y, PALE, &format!("→ nach {two}    ← nach {one}"));
        }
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
}
