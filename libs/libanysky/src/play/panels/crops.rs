//! The crop book at the field, tractor shed and the processing workshops.

use super::*;
use crate::rules::crops::{alternatives, NAMES, TOOLS};
use crate::rules::{ideas, seasons};

impl Draw<'_> {
    pub(super) fn crops(&mut self, n: u16) {
        let Some(b) = self.s.world.building(n) else { return };
        match b.kind {
            Kind::Acre => self.field_book(n),
            Kind::TractorYard => self.tractor_book(n),
            kind => self.workshop_book(n, kind),
        }
    }

    fn field_book(&mut self, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let p = w.crop_status(n);
        let a = self.window(556.0, 282.0, "Fruchtfolge", "");
        let row = |i: f32| a.y + i * k;
        let name = |i: u8| words::t(NAMES[usize::from(i)]);
        let season = words::t(seasons::NAMES[w.season_index() as usize % 4]);
        let title = say!("{} · {} · {} % Ertrag", season, name(p.current), p.yield_percent);
        self.text(Font::Text, a.x, a.y, GOLD, &title);
        let state = match p.streak {
            0 => "Die Erde ruht.",
            1 => "Gesunde Pflanzen",
            2 => "Fraßspuren · Jetzt die Saat wechseln",
            3 => "Schädlingsbefall",
            _ => "Starker Schädlingsbefall",
        };
        self.text(Font::Text, a.x, row(26.0), if p.streak > 1 { RED } else { GREEN }, state);
        let history = say!("Zuletzt geerntet: {} · Folge: {} · Gerät: {}", name(p.last), p.streak, words::t(TOOLS[p.attachment as usize]));
        self.text(Font::Text, a.x, row(52.0), INK, &history);
        let next = say!("Nächste Saat: {} · Ohne Schutz: {} %", name(p.next), p.forecast);
        self.text(Font::Text, a.x, row(87.0), GOLD, &next);
        for (i, label) in NAMES.iter().enumerate() {
            let dx = a.w / NAMES.len() as f32;
            self.button(Area::new(a.x + i as f32 * dx, row(113.0), dx - 3.0 * k, 28.0 * k), Act::Crop(n, i as u8), p.next == i as u8, label);
        }
        let water = [2, 2, 1, 2, 0][usize::from(p.next)];
        let bread = w.stock[Good::Bread as usize];
        let (_, used) = w.forecast(Good::Bread, w.season_index() + 1);
        let line = if used == 0 {
            say!("{} Wasser je Ernte · {} Brot im Lager", water, bread)
        } else {
            say!("{} Wasser je Ernte · Brot für {} min ohne Nachschub", water, bread.max(0) as u64 * 1000 / used)
        };
        self.text(Font::Text, a.x, row(152.0), INK, &line);
        let stock = say!("Pflanzenschutz im Lager: {}", w.stock[Good::Spray as usize]);
        self.text(Font::Text, a.x, row(182.0), GOLD, &stock);
        let treat = if p.treated { "Bereits behandelt" } else { "Jetzt behandeln" };
        let act = if p.streak >= 3 && !p.treated { Act::Crop(n, 5) } else { Act::Nothing };
        self.button(Area::new(a.x, row(207.0), 186.0 * k, 28.0 * k), act, p.treated, treat);
        self.button(Area::new(a.x + 194.0 * k, row(207.0), 238.0 * k, 28.0 * k), Act::Crop(n, 6), p.auto, "Bei Befall automatisch");
        let note = if p.rotate { "Die Saatwalze wechselt die Frucht. Handwahl hebt sie auf." }
            else { "Die nächste Saat gilt ab der kommenden Jahreszeit." };
        self.text(Font::Text, a.x, row(250.0), PALE, note);
    }

    fn tractor_book(&mut self, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let Some(yard) = w.building(n) else { return };
        let p = w.crop_status(n);
        let a = self.window(620.0, 308.0, "Schlepperhof", "");
        self.text(Font::Text, a.x, a.y, GOLD, "Anbaugerät · Montage für 2 Getriebe und 2 Werkzeug");
        for (i, &label) in TOOLS.iter().enumerate() {
            let ready = i == 0 || w.invented(ideas::SEEDER + i as u8 - 1);
            let area = Area::new(a.x + i as f32 * a.w / 4.0, a.y + 24.0 * k, a.w / 4.0 - 4.0 * k, 28.0 * k);
            self.button(area, if ready { Act::Crop(n, i as u8) } else { Act::Nothing }, p.attachment as usize == i, label);
            if !ready {
                self.centered(Font::Small, Area::new(area.x, area.y + 28.0 * k, area.w, 20.0 * k), PALE, "Makerspace");
            }
        }
        let mode = if p.attachment == 1 { Act::Crop(n, 4) } else { Act::Nothing };
        self.button(Area::new(a.x, a.y + 78.0 * k, 230.0 * k, 27.0 * k), mode, false, "Brot und Eintopf säen");
        self.text(Font::Text, a.x + 240.0 * k, a.y + 82.0 * k, PALE, "Saatwalze wechselt drei Kulturen.");
        self.text(Font::Text, a.x, a.y + 116.0 * k, GOLD, "Acker      Heute                    Ertrag       Nächste Saat");
        for (i, &field) in yard.near.iter().take(6).enumerate() {
            let y = a.y + (139.0 + i as f32 * 27.5) * k;
            let crop = w.crop_status(field);
            self.button(Area::new(a.x, y, 70.0 * k, 24.0 * k), Act::Open(Window::Crops(field)), false, &format!("{}", i + 1));
            self.text(Font::Text, a.x + 87.0 * k, y + 3.0 * k, INK, NAMES[crop.current as usize]);
            self.text(Font::Text, a.x + 240.0 * k, y + 3.0 * k, if crop.yield_percent < 90 { RED } else { GREEN }, &format!("{} %", crop.yield_percent));
            self.text(Font::Text, a.x + 340.0 * k, y + 3.0 * k, INK, NAMES[crop.next as usize]);
        }
    }

    fn workshop_book(&mut self, n: u16, kind: Kind) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(525.0, 202.0, kind.spec().name, "");
        let choice = w.crop_status(n).current;
        self.text(Font::Text, a.x, a.y, GOLD, "Rezept wählen · Der laufende Auftrag wird fertig.");
        for (i, r) in kind.spec().recipe.iter().chain(alternatives(kind)).enumerate() {
            let y = a.y + (34.0 + i as f32 * 40.0) * k;
            let mut label = String::new();
            for (j, (good, count)) in r.takes.iter().enumerate() {
                if j > 0 { label.push_str(" + "); }
                label.push_str(&format!("{} {}", count, words::t(good.name())));
            }
            let (good, count) = r.gives[0];
            label.push_str(&format!(" → {} {}", count, words::t(good.name())));
            self.button(Area::new(a.x, y, a.w, 32.0 * k), Act::Crop(n, i as u8), choice as usize == i, &label);
        }
        let note = if kind == Kind::Pharmacy {
            "Zuerst die Medizinreserve füllen, mindestens vier Einheiten."
        } else {
            "Der Warenwechsel wartet auf die letzte Abholung."
        };
        self.text(Font::Text, a.x, a.y + 165.0 * k, PALE, note);
    }
}
