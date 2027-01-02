//! The window of the town watch: what tempts thieves, who walks where at
//! night, what is being looked into, and the book of cases.

use super::*;
use crate::play::cars::Car;
use crate::rules::annals::Line;
use crate::rules::security::{dark, End, File, Tale, Trail, BAG, SACKS, TOUR};
use crate::rules::weather::DAY;
use crate::sound::Effect;

const RISKY: Color = [1.0, 0.45, 0.25, 1.0];
const SAFE: Color = [0.30, 0.78, 0.50, 1.0];
const WATCH: Color = [0.38, 0.56, 1.0, 1.0];
const WALKS: Color = [1.0, 0.95, 0.80, 1.0];
/// Entries of the book that are shown at once.
const LIST: usize = 4;

/// What the watch tells, how it looks and how it sounds.
pub fn tale(tale: Tale) -> (String, Color, Effect) {
    match tale {
        Tale::Shadows => (String::from(words::t("Jemand schleicht nachts um die Lager. Licht und Wachen schrecken ab.")), GOLD, Effect::Wish),
        Tale::Traces(d) => (say!("Spuren am Tor von Lager {}: Nächste Nacht kommt eine Bande", d + 1), RED, Effect::Refuse),
        Tale::Case(end) => {
            let (text, c) = ending(end);
            (String::from(words::t(text)), c, if c == RED { Effect::Refuse } else { Effect::Wish })
        }
    }
}
fn ending(end: End) -> (&'static str, Color) {
    match end {
        End::Empty => ("Diebe fanden nichts", PALE),
        End::Prevented => ("Die Wache hat Diebe vertrieben", GREEN),
        End::Caught => ("Die Streife hat Diebe gestellt", GREEN),
        End::Foiled => ("Ein Einbruch wurde verhindert", GREEN),
        End::Stolen => ("Ein Dieb ist entkommen", RED),
        End::Hidden => ("Eine Bande hat Beute versteckt", RED),
        End::Found => ("Versteckte Beute ist zurück", GREEN),
        End::Gone => ("Versteckte Beute ist verloren", RED),
    }
}

impl Draw<'_> {
    pub(super) fn security(&mut self, about: Option<u16>) {
        let k = self.k;
        let w = &self.s.world;
        let about = about.filter(|n| w.building(*n).is_some());
        let post = about.filter(|n| w.building(*n).is_some_and(|b| matches!(b.kind, Kind::GuardPost | Kind::Precinct)));
        let depot = about.filter(|n| w.building(*n).is_some_and(|b| b.kind == Kind::Depot));
        let target = w.target().filter(|d| w.risk(*d) > 0);
        let a = self.window(694.0, 340.0, "Stadtwache", "");
        let tour = post.map_or(Vec::new(), |n| w.beat_of(n));
        let chart = self.isle_map(Area::new(a.x, a.y, 340.0 * k, 340.0 * k), |n, b| match b.kind {
            Kind::GuardPost | Kind::Precinct => Some(WATCH),
            Kind::Depot => Some(if tour.contains(&n) { GOLD } else if target == Some(n) { RISKY } else { SAFE }),
            _ => None,
        });
        // A click on a depot opens its report, or puts it on the tour that is shown.
        for (n, b) in w.all().filter(|(_, b)| matches!(b.kind, Kind::Depot | Kind::GuardPost | Kind::Precinct)) {
            let lot = chart.lot(b);
            if about == Some(n) {
                let d = 2.0 * k;
                for e in [Area::new(lot.x - d, lot.y - d, lot.w + 2.0 * d, d), Area::new(lot.x - d, lot.y + lot.h, lot.w + 2.0 * d, d), Area::new(lot.x - d, lot.y, d, lot.h), Area::new(lot.x + lot.w, lot.y, d, lot.h)] { self.p.fill(e, INK); }
            }
            let act = match post { Some(station) if b.kind == Kind::Depot => Act::Do(Command::Tour { station, depot: n }), _ => Act::Open(Window::Security(Some(n))) };
            self.spots.push((lot, act));
        }
        for (i, d) in tour.iter().enumerate() {
            if let Some(b) = w.building(*d) { let lot = chart.lot(b); self.centered(Font::Small, lot, [0.10, 0.06, 0.03, 1.0], &format!("{}", i + 1)); }
        }
        let walkers = w.security.patrols.values().map(|p| (&p.ride, WALKS)).chain(w.security.sleuths.values().map(|x| (&x.ride, WATCH)))
            .chain(w.security.crime.iter().filter(|c| c.loot.is_some()).map(|c| (&c.ride, RISKY)));
        for (ride, c) in walkers {
            let at = chart.field(ride.field_at(w.now));
            self.p.dot(at, 5.0 * k, [0.05, 0.10, 0.12, 1.0]);
            self.p.dot(at, 3.6 * k, c);
        }
        if let Some(h) = w.security.hide {
            let at = chart.field(h.field);
            self.p.dot(at, (7.0 + 1.5 * sin(self.s.clock * 4.0)) * k, RISKY);
            self.p.dot(at, 4.0 * k, [0.05, 0.10, 0.12, 1.0]);
        }
        let (x, wide) = (a.x + 358.0 * k, 318.0 * k);
        let mut y = a.y + 2.0 * k;
        match (post, depot.or(target)) {
            (Some(n), _) => self.station_part(n, x, y, wide),
            (None, Some(d)) => self.depot_part(d, x, y),
            _ => {
                y += self.p.block(self.l, Font::Text, [x, y], wide, GREEN, if w.tempting() { "Kein Lager lockt Diebe an." } else { "Erst ab 30 Bewohnern und zwei Lagern kommen nachts Diebe." }) + 6.0 * k;
                self.p.block(self.l, Font::Small, [x, y], wide, PALE, "Diebe nehmen Stahl, Messing und Getriebe, wenn mindestens 10 Stück mehr im Lager liegen, als der Handel halten soll.");
            }
        }
        // The book of cases.
        let y = a.y + 210.0 * k;
        let of = |line| w.annals.now.of(line);
        self.text(Font::Text, x, y, GOLD, "Fallbuch");
        self.text(Font::Small, x, y + 20.0 * k, INK, &say!("Diese Saison: versucht {}, verhindert {}, verloren {}", of(Line::Attempts), of(Line::Prevented), of(Line::Lost)));
        let vault: u32 = w.security.vault.iter().map(|n| u32::from(*n)).sum();
        let list: Vec<File> = w.security.files.iter().take(if vault > 0 { LIST - 1 } else { LIST }).copied().collect();
        let mut y = y + 42.0 * k;
        if list.is_empty() { self.text(Font::Small, x, y, PALE, "Noch kein Fall"); }
        for f in list {
            let (text, c) = ending(f.end);
            self.p.dot([x + 5.0 * k, y + 8.0 * k], 3.6 * k, c);
            self.text(Font::Small, x + 16.0 * k, y, PALE, &say!("Tag {}, Lager {}", f.when / DAY + 1, f.depot + 1));
            let loot = f.loot.map_or(String::new(), |(g, n)| format!(" ({} {})", n, words::t(g.name())));
            self.text(Font::Small, x + 108.0 * k, y, INK, &format!("{}{}", words::t(text), loot));
            y += 19.0 * k;
        }
        if vault > 0 { self.text(Font::Small, x, y, GOLD, &say!("Asservatenkammer: {} Stück warten auf Platz im Lager", vault)); }
    }

    /// Why somebody would come to this depot, what they would take, and who looks after it.
    fn depot_part(&mut self, d: u16, x: f32, mut y: f32) {
        let k = self.k;
        let w = &self.s.world;
        let line = self.high(Font::Text) + 5.0 * k;
        let risk = w.risk(d);
        self.text(Font::Text, x, y, GOLD, &say!("Lager {}: Risiko {} % pro Nacht", d + 1, risk));
        y += line + 2.0 * k;
        let lit = w.lit(d);
        let gang = w.security.scouted.is_some_and(|s| s.0 == d);
        let prey = w.prey();
        let mut rows: Vec<(Color, String)> = Vec::new();
        rows.push(match prey {
            Some((g, n)) => (if risk > 0 { RISKY } else { SAFE }, say!("Frei verfügbar: {} {}", n, words::t(g.name()))),
            None => (SAFE, String::from("Nichts liegt ungenutzt herum")),
        });
        if prey.is_some() && risk == 0 { rows.push((SAFE, String::from("Ein anderes Lager lockt mehr"))); }
        rows.push(if lit { (SAFE, String::from("Eine Messinglaterne steht in der Nähe")) } else { (RISKY, String::from("Keine Messinglaterne im Umkreis von 3 Feldern")) });
        rows.push(if w.guarded(d) { (SAFE, String::from("Gerade bewacht")) } else if let Some(t) = w.next_patrol(d) { (SAFE, say!("Nächste Streife in {}", clock(t.saturating_sub(w.now)))) } else if w.security.beats(w, d) { (SAFE, if dark(w.now) { String::from("Liegt auf der Runde einer Streife") } else { say!("Nächste Streife in {}", clock(DAY / 2 - w.now % DAY)) }) } else { (RISKY, String::from("Keine Streife kommt hierher")) });
        if let Some((g, n)) = prey.filter(|_| risk > 0 || gang) {
            rows.push((PALE, say!("Möglicher Verlust: {} {}", if gang { SACKS } else { BAG }.min(n as u16), words::t(g.name()))));
        }
        if gang { rows.push((RISKY, String::from("Eine Bande hat das Lager ausgekundschaftet"))); }
        for (c, text) in rows {
            self.p.dot([x + 6.0 * k, y + 8.0 * k], 4.0 * k, c);
            self.text(Font::Text, x + 18.0 * k, y, INK, &text);
            y += line;
        }
    }

    /// The tour of a station, and the work of an investigator.
    fn station_part(&mut self, n: u16, x: f32, mut y: f32, wide: f32) {
        let k = self.k;
        let w = &self.s.world;
        let line = self.high(Font::Text) + 5.0 * k;
        let Some(b) = w.building(n) else { return };
        let (kind, tour) = (b.kind, w.beat_of(n));
        self.text(Font::Text, x, y, GOLD, kind.spec().name);
        y += line + 2.0 * k;
        let names: Vec<String> = tour.iter().map(|d| format!("{}", d + 1)).collect();
        self.text(Font::Text, x, y, INK, &if names.is_empty() { String::from("Kein Lager auf der Runde") } else { say!("Runde zu Lager {}", names.join(", ")) });
        y += line;
        y += self.p.block(self.l, Font::Small, [x, y], wide, PALE, &say!("Klicke auf der Karte bis zu {} Lager an. Ohne Auswahl geht die Streife zum nächsten.", TOUR)) + 4.0 * k;
        let doing = match w.security.patrols.get(&n) {
            Some(_) => { let (goal, task) = Car::Patrol(n).task(w); format!("{}: {}", words::t(task), words::t(&goal)) }
            None => String::from("Die Streife beginnt am Abend"),
        };
        self.text(Font::Text, x, y, INK, &doing);
        y += line;
        if kind != Kind::Precinct { return; }
        let doing = match w.security.sleuths.get(&n) {
            Some(_) => { let (goal, task) = Car::Sleuth(n).task(w); format!("{} {}: {}", words::t("Ermittler"), words::t(task), words::t(&goal)) }
            None => String::from("Der Ermittler ist frei"),
        };
        self.text(Font::Text, x, y, INK, &doing);
        y += line + 2.0 * k;
        for (i, (trail, name)) in [(Trail::Hide, "Zum Versteck"), (Trail::Traces, "Zu den Spuren")].into_iter().enumerate() {
            self.deed(Area::new(x + i as f32 * 162.0 * k, y, 154.0 * k, 26.0 * k), Act::Do(Command::Investigate { station: n, trail }), w.can_investigate(n, trail), name);
        }
    }

    /// Notes of the plate of a station or a depot.
    pub(super) fn security_notes(&self, n: u16, notes: &mut Vec<String>) {
        let w = &self.s.world;
        let Some(b) = w.building(n) else { return };
        if b.kind == Kind::Depot && w.tempting() {
            let risk = w.risk(n);
            notes.push(if risk > 0 { say!("Diebstahl: {} % pro Nacht", risk) } else { String::from("Lockt keine Diebe an") });
        }
        if !matches!(b.kind, Kind::GuardPost | Kind::Precinct) { return; }
        notes.push(match w.security.patrols.get(&n) {
            Some(_) => { let (goal, task) = Car::Patrol(n).task(w); format!("{}: {}", words::t(task), words::t(&goal)) }
            None => String::from("Die Streife beginnt am Abend"),
        });
        if let Some(x) = w.security.sleuths.get(&n).filter(|x| x.trail != Trail::Home) {
            notes.push(say!("Ermittelt noch {}", clock(x.ride.until.saturating_sub(w.now))));
        }
    }
}
