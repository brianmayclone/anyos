//! School register and placement of a pair of children in a workshop.
use super::*;
use crate::rules::World;
use crate::rules::education::SHIFT;
use crate::rules::seasons::{LENGTH, NAMES};

const ROWS: usize = 6;

/// The same short description appears both at the house and in the register.
pub(super) fn stage(w: &World, n: u16) -> (String, Color) {
    let Some(house) = w.building(n) else { return (String::new(), PALE) };
    let e = house.education;
    if e.children == 0 {
        return (String::from("Neue Gruppe im Frühling"), PALE);
    }
    if let Some(business) = e.business {
        let label = w.building(business).map_or("", |b| b.kind.spec().name);
        let ready = w.building(business).is_some_and(|b| b.on)
            && e.mentor.and_then(|id| w.building(id)).is_some_and(|b| b.on);
        return if !ready {
            (String::from("Lehre pausiert · Betrieb aus"), RED)
        } else if w.stock[Good::Tool as usize] < 1 {
            (String::from("Lehre pausiert · Werkzeug fehlt"), RED)
        } else {
            (say!("Lehre: {}", label), GREEN)
        };
    }
    if e.lessons >= 2 {
        return (String::from("Bereit für die Lehre"), GREEN);
    }
    if let Some(school) = e.school {
        return (say!("Schule {} · {} / 2 Saisons", school + 1, e.lessons), INK);
    }
    (say!("Warteliste · {} / 2 Saisons", e.lessons), GOLD)
}

impl Draw<'_> {
    fn register(&mut self) -> Area {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(694.0, 394.0, "Familien & Bildung", "");
        self.tabs(a, &[("Familien", Window::Education), ("Schulplätze", Window::Classes), ("Bewohner", Window::Homes)]);
        let next = NAMES[(w.season_index() as usize + 1) % 4];
        let when = say!("{} in {}", next, clock(LENGTH - w.season_elapsed()));
        self.text(Font::Text, a.x + a.w - self.l.width(Font::Text, &when), a.y + 5.0 * k, PALE, &when);
        a
    }

    pub(super) fn education(&mut self) {
        let w = &self.s.world;
        let k = self.k;
        let a = self.register();
        let mut homes = Vec::new();
        let (mut pupils, mut waiting, mut graduates, mut learning) = (0, 0, 0, 0);
        for (n, b) in w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0) {
            let e = b.education;
            homes.push(n);
            let count = u32::from(e.children);
            if e.business.is_some() {
                learning += count;
            } else if e.lessons >= 2 {
                graduates += count;
            } else if e.school.is_some() {
                pupils += count;
            } else {
                waiting += count;
            }
        }
        // Put the chosen house, then families ready to choose a trade, at the front.
        homes.sort_by_key(|&n| {
            let e = w.building(n).unwrap().education;
            (Some(n) != self.s.chosen, e.lessons < 2 || e.business.is_some(), e.children == 0, n)
        });
        let summary = say!("{} Kinder · {} warten · {} in der Schule · {} bereit · {} in Lehre", w.children(), waiting, pupils, graduates, learning);
        self.text(Font::Text, a.x, a.y + 40.0 * k, GOLD, &summary);
        let page = self.pages(a, homes.len().div_ceil(ROWS));
        for (i, &n) in homes.iter().skip(page * ROWS).take(ROWS).enumerate() {
            let Some(h) = w.building(n) else { continue };
            let e = h.education;
            let y = a.y + (70.0 + i as f32 * 41.0) * k;
            let row = |x: f32, wide: f32| Area::new(a.x + x * k, y + 5.0 * k, wide * k, 27.0 * k);
            let (line, color) = stage(w, n);
            self.p.fill(Area::new(a.x, y, a.w, 37.0 * k), [0.17, 0.12, 0.08, 0.88]);
            self.button(row(5.0, 107.0), Act::GoTo(n), false, &say!("Haus {}", n + 1));
            self.text(Font::Text, a.x + 124.0 * k, y + 10.0 * k, color, &line);
            let x = a.x + 374.0 * k;
            if let Some(business) = e.business {
                self.text(Font::Small, x, y + 11.0 * k, INK, &say!("Betrieb {}", business + 1));
                self.button(row(524.0, 165.0), Act::Open(Window::Apprentices(n)), false, "Lehre ansehen");
            } else if e.children > 0 && e.lessons >= 2 {
                self.text(Font::Small, x, y + 11.0 * k, PALE, &say!("Wartezeit: {} / 4", e.waiting));
                self.button(row(524.0, 165.0), Act::Open(Window::Apprentices(n)), true, "Lehrbetrieb wählen");
            } else if e.children > 0 {
                for (index, kind) in [Kind::Playground, Kind::Kindergarten].into_iter().enumerate() {
                    let px = x + (index as f32 * 148.0) * k;
                    let near = w.near_child_place(n, kind);
                    self.p.icon(kind_icon(kind), Area::new(px, y + 5.0 * k, 26.0 * k, 26.0 * k), if near.is_some() { 1.0 } else { 0.62 });
                    self.text(Font::Small, px + 30.0 * k, y + 11.0 * k, if near.is_some() { GREEN } else { PALE }, kind.spec().name);
                    if let Some(id) = near {
                        self.spots.push((Area::new(px, y, 140.0 * k, 37.0 * k), Act::GoTo(id)));
                    }
                }
            }
        }
        if homes.is_empty() {
            self.centered(Font::Text, Area::new(a.x, a.y + 108.0*k, a.w, 46.0*k), GOLD, "Mit den ersten Bewohnern ziehen Familien ein.");
        }
        self.p.block(self.l, Font::Small, [a.x, a.y + 320.0*k], a.w, INK,
            "Nach zwei Schulsaisons können die Kinder eine Lehre beginnen. Wer vier Saisons auf eine Lehrstelle wartet, schließt regulär ab.");
        self.text(Font::Small, a.x, a.y + 372.0*k, PALE, "Die nächste Gruppe zieht im Frühling ein.");
    }

    pub(super) fn classes(&mut self) {
        let w = &self.s.world;
        let k = self.k;
        let a = self.register();
        let mut schools = Vec::new();
        let mut seats = 0u32;
        let mut demand = 0u32;
        for (n, b) in w.all() {
            if b.kind == Kind::School {
                schools.push(n);
                seats += u32::from(w.school_capacity(n));
            } else if b.kind == Kind::House && b.education.lessons < 2 {
                demand += u32::from(b.education.children);
            }
        }
        schools.sort_by_key(|&n| Some(n) != self.s.chosen);
        self.text(Font::Text, a.x, a.y + 40.0*k, GOLD, &say!("{} Schulkinder · {} Plätze · Zuteilung zu Saisonbeginn", demand, seats));
        let page = self.pages(a, schools.len().div_ceil(ROWS));
        for (i, &school) in schools.iter().skip(page * ROWS).take(ROWS).enumerate() {
            let Some(b) = w.building(school) else { continue };
            let y = a.y + (70.0 + i as f32 * 41.0) * k;
            let row = |x: f32, wide: f32| Area::new(a.x + x * k, y + 5.0*k, wide*k, 27.0*k);
            let (used, capacity) = (w.class_size(school), w.school_capacity(school));
            self.p.fill(Area::new(a.x, y, a.w, 37.0*k), [0.17, 0.12, 0.08, 0.88]);
            self.button(row(5.0, 126.0), Act::GoTo(school), false, &say!("Schule {}", school + 1));
            self.text(Font::Text, a.x + 145.0*k, y + 10.0*k, INK, &say!("{} / {} Plätze", used, capacity));
            self.p.bar(Area::new(a.x + 250.0*k, y + 15.0*k, 110.0*k, 8.0*k), f32::from(used) / f32::from(capacity.max(1)), if used >= capacity { GOLD } else { GREEN });
            self.text(Font::Small, a.x + 373.0*k, y + 11.0*k, if b.on { GREEN } else { RED }, if b.on { "Geöffnet" } else { "Geschlossen" });
            if b.education.shift {
                self.centered(Font::Text, row(481.0, 208.0), GREEN, "Zweite Schicht aktiv");
            } else {
                self.deed(row(481.0, 208.0), Act::Do(Command::SecondShift { school }), w.can_second_shift(school), &say!("+4 Plätze · {} Kronen", SHIFT));
            }
        }
        if schools.is_empty() {
            self.centered(Font::Text, Area::new(a.x, a.y + 108.0*k, a.w, 46.0*k), GOLD, "Baue eine Schule im Umkreis von acht Feldern um die Wohnhäuser.");
        }
        self.p.block(self.l, Font::Small, [a.x, a.y + 322.0*k], a.w, INK,
            "Die Schule nimmt zuerst die Kinder auf, die am längsten warten. Ein Kindergarten in der Nähe hilft bei gleicher Wartezeit.");
        self.text(Font::Small, a.x, a.y + 372.0*k, PALE, "Eine zweite Schicht erhöht die Kapazität dauerhaft.");
    }

    pub(super) fn apprentices(&mut self, home: u16) {
        let w = &self.s.world;
        let k = self.k;
        let a = self.window(694.0, 394.0, "Lehrbetrieb wählen", "");
        self.button(Area::new(a.x, a.y, 136.0*k, 25.0*k), Act::Open(Window::Education), false, "Familien");
        self.text(Font::Text, a.x + 154.0*k, a.y + 4.0*k, GOLD, &say!("Haus {} · Eine Saison im Betrieb mit einem Makerspace", home + 1));
        let Some(h) = w.building(home).filter(|b| b.kind == Kind::House && b.education.children > 0 && b.education.lessons >= 2) else {
            self.text(Font::Text, a.x, a.y + 55.0*k, PALE, "Diese Gruppe hat schon abgeschlossen.");
            return;
        };
        let active = h.education.business;
        if let Some(business) = active {
            let (line, color) = stage(w, home);
            self.text(Font::Text, a.x, a.y + 51.0*k, color, &line);
            self.button(Area::new(a.x + 475.0*k, a.y + 44.0*k, 212.0*k, 28.0*k), Act::Do(Command::Apprentice {home, business}), false, "Lehre abbrechen");
            self.button(Area::new(a.x, a.y + 95.0*k, 250.0*k, 28.0*k), Act::GoTo(business), false, &say!("Betrieb {}", business + 1));
            if let Some(mentor) = h.education.mentor {
                self.button(Area::new(a.x + 260.0*k, a.y + 95.0*k, 220.0*k, 28.0*k), Act::GoTo(mentor), false, &say!("Makerspace {}", mentor + 1));
            }
            let remaining = h.education.started.saturating_add(LENGTH).saturating_sub(w.now);
            let check = LENGTH - w.season_elapsed();
            let exam = if remaining > check { check + LENGTH } else { check };
            self.text(Font::Text, a.x, a.y + 148.0*k, GOLD, &say!("Nächster Prüfungstermin in {}", clock(exam)));
        } else {
            self.text(Font::Text, a.x, a.y + 45.0*k, GOLD, &say!("Werkzeug im Lager: {}", w.stock[Good::Tool as usize]));
            if w.free_mentor().is_none() {
                self.text(Font::Text, a.x + 276.0*k, a.y + 45.0*k, RED, "Ein freier, aktiver Makerspace fehlt.");
            }
            // Build the register once. Checking every employer against every
            // household inside the sort would make large towns expensive.
            let mut taken: Vec<_> = w.all().filter_map(|(_, b)| b.education.business).collect();
            taken.sort_unstable();
            let mut employers: Vec<_> = w.all().filter(|(n, _)| w.is_employer(*n)).collect();
            employers.sort_by_key(|(n, _)| w.trained(*n) || taken.binary_search(n).is_ok());
            let page = self.pages(a, employers.len().div_ceil(ROWS));
            for (i, &(n, b)) in employers.iter().skip(page * ROWS).take(ROWS).enumerate() {
                let y = a.y + (74.0 + 40.0*i as f32)*k;
                let row = |x: f32, wide: f32| Area::new(a.x + x*k, y+4.0*k, wide*k, 27.0*k);
                self.p.fill(Area::new(a.x, y, a.w, 35.0*k), [0.17, 0.12, 0.08, 0.88]);
                self.p.icon(kind_icon(b.kind), Area::new(a.x + 6.0*k, y+2.0*k, 31.0*k, 31.0*k), 1.0);
                self.button(row(43.0, 255.0), Act::GoTo(n), false, &say!("{} · {}", b.kind.spec().name, n+1));
                if w.trained(n) {
                    self.text(Font::Small, a.x+310.0*k, y+10.0*k, GREEN, &say!("10 % kürzer · {}", clock(b.education.until.saturating_sub(w.now))));
                }
                else if taken.binary_search(&n).is_ok() {
                    self.text(Font::Small, a.x+310.0*k, y+10.0*k, GOLD, "Lehrstelle belegt");
                } else if !b.on {
                    self.text(Font::Small, a.x+310.0*k, y+10.0*k, RED, "Geschlossen");
                }
                self.deed(row(504.0, 185.0), Act::Do(Command::Apprentice {home, business:n}), w.can_apprentice(home,n), "Lehre beginnen");
            }
            if employers.is_empty() {
                self.text(Font::Text, a.x, a.y + 105.0*k, PALE, "Baue einen Betrieb, der Waren herstellt.");
            }
        }
        self.p.block(self.l, Font::Small, [a.x, a.y + 320.0 * k], a.w, INK,
            "Eine Lehre kostet ein Werkzeug. Ohne Werkzeug pausiert die Lehre. Nach dem Abschluss sinkt die Produktionszeit im gewählten Betrieb für ein Jahr um 10 %.");
    }
}
