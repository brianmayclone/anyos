//! What the town office takes care of in the next season: where, for whom,
//! what it brings and what it costs, before anything is promised.

use super::*;
use crate::rules::projects::{slots, Project, COUNT, NAMES};
use crate::rules::seasons::{self, LENGTH};
use crate::rules::World;

/// Lanes that are offered for a playground.
const LANES: usize = 8;

/// What each of them does.
const EFFECTS: [&str; COUNT] = [
    "Häuser im Gebiet des Lagers brauchen im Winter nur halb so viel zusätzliche Briketts.",
    "Vier weitere Kinder gehen eine Saison lang zur Schule.",
    "Familien in dieser Gasse haben eine Saison lang einen Treffpunkt vor der Tür.",
    "Eine Praxis auf Rädern mit zwei Plätzen behandelt Häuser im Gebiet des Lagers.",
    "Ein Wächter steht jede Nacht an diesem Lager.",
];

/// Everywhere this kind of project could be.
pub(super) fn targets(w: &World, what: u8) -> Vec<Project> {
    let all = |kind: Kind| w.all().filter(|(_, b)| b.kind == kind).map(|(n, _)| n).collect::<Vec<_>>();
    let places = match what {
        1 => all(Kind::School),
        2 => w.lanes(LANES),
        _ => all(Kind::Depot),
    };
    places.into_iter().filter_map(|n| Project::from(what, n)).collect()
}

impl Draw<'_> {
    /// What a project can do there, in numbers of today.
    fn promise(&self, p: Project) -> String {
        let w = &self.s.world;
        let houses = w.served_by(p).len();
        match p {
            Project::Warmth(d) => say!("{} Häuser sparen zusammen etwa {} Briketts", houses, w.warmth_saves(d)),
            Project::Shift(_) => say!("{} Kinder warten hier auf einen Platz", houses * 2),
            Project::Play(_) => say!("{} Familien wohnen in dieser Gasse", houses),
            Project::Surgery(_) => say!("{} Häuser gehören zu diesem Lager", houses),
            Project::Watch(_) => String::from("Wer dort zugreift, wird gestellt."),
        }
    }
    fn target_name(&self, p: Project, at: usize) -> String {
        let (what, n) = p.parts();
        match what { 1 => say!("Schule {}", n + 1), 2 => say!("Gasse {}", at + 1), _ => say!("Lager {}", n + 1) }
    }

    pub(super) fn projects(&mut self, n: u16) {
        let Some(a) = self.office(n, 358.0) else { return };
        let k = self.k;
        let w = &self.s.world;
        let room = w.building(n).map_or(1, |b| slots(b.level));
        let list = &w.projects;
        let next = (w.season_index() as usize + 1) % 4;
        let head = say!("Für {} in {}: {} von {} geplant", seasons::NAMES[next], clock(LENGTH - w.season_elapsed()), list.planned.iter().flatten().count(), room);
        self.text(Font::Text, a.x, a.y, GOLD, &head);
        let chosen = self.s.project.0.min(COUNT as u8 - 1);
        for (i, name) in NAMES.into_iter().enumerate() {
            let y = a.y + (28.0 + 33.0 * i as f32) * k;
            let has = |l: &[Option<Project>]| l.iter().flatten().any(|p| usize::from(p.what()) == i);
            self.button(Area::new(a.x, y, 222.0 * k, 28.0 * k), Act::Project(i as u8), usize::from(chosen) == i, name);
            for (there, x, c) in [(has(&list.active), 231.0, GREEN), (has(&list.planned), 244.0, GOLD)] {
                if there { self.p.dot([a.x + x * k, y + 14.0 * k], 5.0 * k, c); }
            }
        }
        // What the office is at now, and what it could not pay for.
        let mut y = a.y + 204.0 * k;
        self.text(Font::Text, a.x, y, GOLD, "Läuft in dieser Saison");
        y += 24.0 * k;
        for p in list.active.iter().flatten() {
            self.p.dot([a.x + 6.0 * k, y + 9.0 * k], 4.0 * k, GREEN);
            self.text(Font::Text, a.x + 17.0 * k, y, INK, p.name());
            y += 22.0 * k;
        }
        for s in list.short.iter().flatten() {
            let mut missing = String::new();
            if s.crowns > 0 { missing = say!("{} Kronen", s.crowns); }
            if let Some((good, n)) = s.good {
                if !missing.is_empty() { missing.push_str(", "); }
                missing.push_str(&format!("{} {}", n, words::t(good.name())));
            }
            self.text(Font::Text, a.x, y, RED, s.project.name());
            self.text(Font::Small, a.x, y + 21.0 * k, RED, &say!("Nicht begonnen, es fehlten: {}", missing));
            y += 42.0 * k;
        }
        if list.active.iter().chain(&[None]).flatten().next().is_none() && list.short.iter().flatten().next().is_none() {
            self.text(Font::Text, a.x, y, PALE, "Nichts");
        }
        self.project(Area::new(a.x + 272.0 * k, a.y + 28.0 * k, a.w - 272.0 * k, a.h - 28.0 * k), chosen, self.s.project.1);
    }

    /// One project with the place it is for.
    fn project(&mut self, a: Area, what: u8, at: usize) {
        let k = self.k;
        let w = &self.s.world;
        let line = 25.0 * k;
        self.text(Font::Title, a.x, a.y - 3.0 * k, GOLD, NAMES[usize::from(what)]);
        let mut y = a.y + 30.0 * k;
        y += self.p.block(self.l, Font::Text, [a.x, y], a.w, INK, EFFECTS[usize::from(what)]) + 12.0 * k;
        let all = targets(w, what);
        let Some(&p) = all.get(at % all.len().max(1)) else {
            let text = match what { 1 => "Dafür braucht die Insel eine Schule.", 2 => "Hier wohnt noch keine Familie an einer Straße.", _ => "Dafür braucht die Insel ein Lager." };
            self.p.block(self.l, Font::Text, [a.x, y], a.w, PALE, text);
            return;
        };
        let count = all.len();
        let here = at % count;
        let name = self.target_name(p, here);
        self.stepper(Area::new(a.x, y, 250.0 * k, 26.0 * k), Act::Aim((here + count - 1) % count), Act::Aim((here + 1) % count), &name);
        let houses = w.served_by(p);
        let goal = if what == 2 { houses.first().copied() } else { Some(p.parts().1) };
        if let Some(goal) = goal {
            self.button(Area::new(a.x + 262.0 * k, y, 120.0 * k, 26.0 * k), Act::GoTo(goal), false, "Zeigen");
        }
        y += 36.0 * k;
        let promise = self.promise(p);
        self.text(Font::Text, a.x, y, GREEN, &promise);
        y += line;
        let (crowns, goods) = p.price();
        self.cost(a.x, y, crowns, goods, true);
        y += line;
        self.p.block(self.l, Font::Small, [a.x, y], a.w, PALE, "Bezahlt wird einmal, wenn die Saison beginnt. Fehlt dann etwas, bleibt der Platz frei. Danach endet das Vorhaben von selbst.");
        let (y, planned) = (a.y + a.h - 32.0 * k, w.projects.planned.iter().flatten().find(|o| o.what() == what).copied());
        if planned == Some(p) {
            self.text(Font::Text, a.x, y + 5.0 * k, GREEN, "Geplant");
        } else {
            self.deed(Area::new(a.x, y, 190.0 * k, 28.0 * k), Act::Do(Command::Plan(p)), w.can_plan(p), if planned.is_some() { "Hierher verlegen" } else { "Einplanen" });
        }
        // Somewhere else, so that a second click never takes it back.
        if planned.is_some() {
            self.button(Area::new(a.x + 262.0 * k, y, 120.0 * k, 28.0 * k), Act::Do(Command::DropPlan(what)), false, "Absagen");
        }
    }
}
