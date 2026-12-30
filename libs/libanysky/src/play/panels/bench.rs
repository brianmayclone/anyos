//! A live model on the left, the parts and their effects on the right.

use super::*;
use crate::rules::bench::{Design, LIMIT};

impl Draw<'_> {
    pub(super) fn bench(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let d = self.s.draft;
        let a = self.window(704.0, 416.0, "Tüftelbank", "");
        let x = a.x + 338.0 * k;
        let wide = a.w - 338.0 * k;
        self.p.bench(Area::new(a.x, a.y, 320.0 * k, 278.0 * k), [d.boiler, d.gears, d.tubes, d.board]);
        self.text(Font::Text, a.x, a.y + 289.0 * k, GOLD, "Name des Bauplans");
        self.field(Area::new(a.x, a.y + 312.0 * k, 320.0 * k, 32.0 * k));
        self.button(Area::new(a.x, a.y + 355.0 * k, 156.0 * k, 28.0 * k), Act::Open(Window::Plans), false, &alloc::format!("Baupläne  {} / {}", w.plans.len(), LIMIT));
        self.button(Area::new(a.x + 162.0 * k, a.y + 355.0 * k, 158.0 * k, 28.0 * k), Act::Open(Window::Homes), false, "Erfindungen");

        self.stepper(Area::new(x, a.y, wide, 30.0 * k), Act::Part(0, -1), Act::Part(0, 1), d.kind.spec().name);
        self.recipe(x, a.y + 39.0 * k, d.kind, d.speed());
        let parts = [
            ("Kessel", d.boiler, "Spart Energie, dämpft Lärm und bremst etwas."),
            ("Getriebe", d.gears, "Schneller, lauter und energiehungriger."),
            ("Röhren", d.tubes, "Mehr Tempo bei höherem Verbrauch."),
            ("Platine", d.board, "Dämpft Lärm und schützt im Sturm vor Drosselung."),
        ];
        for (i, ((name, count, hint), (good, _))) in parts.into_iter().zip(d.cost()).enumerate() {
            let y = a.y + (70.0 + i as f32 * 34.0) * k;
            self.p.icon(good_icon(good), Area::new(x, y, 24.0 * k, 24.0 * k), 1.0);
            self.text(Font::Text, x + 32.0 * k, y + 4.0 * k, INK, name);
            let right = x + wide - 132.0 * k;
            let slot = i + 1;
            for (n, sign, by) in [(0, "-", -1), (2, "+", 1)] {
                let adjust = if count == n { Act::Nothing } else { Act::Part(slot, by) };
                let at = if by < 0 { right } else { right + 98.0 * k };
                self.button(Area::new(at, y, 34.0 * k, 26.0 * k), adjust, false, sign);
            }
            self.centered(Font::Title, Area::new(right + 34.0 * k, y, 64.0 * k, 26.0 * k), if count > 0 { GOLD } else { PALE }, &format!("{}", count));
            if self.hot(Area::new(x, y, wide, 26.0 * k)) {
                self.late = Some((x.min(self.width() - self.l.width(Font::Text, hint) - 28.0 * k), y - 36.0 * k, String::from(hint)));
            }
        }

        self.measures(Area::new(x, a.y + 214.0 * k, wide, 78.0 * k), d);
        self.text(Font::Text, x, a.y + 301.0 * k, GOLD, "Baukosten je Maschine");
        self.cost(x, a.y + 323.0 * k, d.kind.spec().crowns, &d.price(), false);
        let (why, save) = match self.s.revising {
            Some(i) => (w.can_replace_design(i, &self.s.field, d), "Änderungen übernehmen"),
            None => (w.can_design(&self.s.field, d), "Bauplan speichern und bauen"),
        };
        self.deed(Area::new(x, a.y + 355.0 * k, wide, 28.0 * k), Act::Design, why, save);
        let (color, note) = match why {
            Ok(()) => (PALE, "Beim Bauen werden die Waren aus dem Lager genommen."),
            Err(why) => (RED, why.text()),
        };
        self.centered(Font::Text, Area::new(a.x, a.y + 390.0 * k, a.w, 24.0 * k), color, note);
    }

    fn measures(&mut self, a: Area, d: Design) {
        let k = self.k;
        let watt = if d.power() > 0 { alloc::format!("{} kW Strom", d.power()) } else { alloc::format!("{} kW Dampf", d.steam()) };
        let values = [
            ("Tempo", format!("{} %", d.speed()), d.speed() as f32 / 180.0),
            ("Bedarf", watt, (d.power() + d.steam()) as f32 / 100.0),
            ("Lärm", alloc::format!("{} Felder", d.noise()), d.noise() as f32 / 5.0),
            ("Sturmschutz", format!("{} %", d.shield()), d.shield() as f32 / 100.0),
        ];
        for (i, (label, value, rate)) in values.iter().enumerate() {
            let x = a.x + i as f32 * a.w / 4.0;
            self.p.gauge([x + a.w / 8.0, a.y + 19.0 * k], 18.0 * k, *rate, false);
            self.centered(Font::Small, Area::new(x, a.y + 40.0 * k, a.w / 4.0, 17.0 * k), PALE, label);
            self.centered(Font::Small, Area::new(x, a.y + 58.0 * k, a.w / 4.0, 17.0 * k), GOLD, value);
        }
    }

    /// A name may itself be a word in the dictionary. Keep the spelling the player chose.
    pub(super) fn plan_name(&mut self, x: f32, y: f32, wide: f32, name: &str) {
        let font = if self.l.width(Font::Text, name) > wide { Font::Small } else { Font::Text };
        self.p.text(self.l, font, [x, y], GOLD, name);
    }

    pub(super) fn plans(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(692.0, 418.0, "Baupläne", "");
        self.button(Area::new(a.x, a.y, 162.0 * k, 28.0 * k), Act::Open(Window::Bench), false, "Tüftelbank");
        if w.plans.is_empty() {
            self.centered(Font::Text, a, PALE, "Entwirf deine erste Maschine an der Tüftelbank im Makerspace.");
        }
        for (i, plan) in w.plans.iter().enumerate() {
            let y = a.y + (38.0 + i as f32 * 47.0) * k;
            let d = plan.design;
            let tool = Tool::Plan(i as u8, d.kind);
            self.p.icon(kind_icon(d.kind), Area::new(a.x, y, 38.0 * k, 38.0 * k), 1.0);
            let x = a.x + 46.0 * k;
            self.plan_name(x, y, 256.0 * k, &plan.name);
            self.text(Font::Small, x + 266.0 * k, y + 2.0 * k, PALE, d.kind.spec().name);
            self.cost(x, y + 20.0 * k, d.kind.spec().crowns, &d.price(), false);
            let edit = Area::new(a.x + a.w - 228.0 * k, y + 5.0 * k, 130.0 * k, 28.0 * k);
            let free = w.can_replace_plan(i as u8);
            self.button(edit, if free { Act::Revise(i as u8) } else { Act::Nothing }, free, "Überarbeiten");
            if !free && self.hot(edit) {
                self.late = Some((x, y - 34.0 * k, String::from(Refused::PlanUsed.text())));
            }
            self.button(Area::new(a.x + a.w - 92.0 * k, y + 5.0 * k, 92.0 * k, 28.0 * k), Act::Pick(tool), tool.closed(w).is_none(), "Bauen");
        }
    }
}
