//! One yard, its installed excavator, the next conversion and its own fleet.

use super::*;
use crate::rules::haul::{spec, MATERIAL, UNLOAD};

impl Draw<'_> {
    pub(super) fn digger(&mut self, n: u16) {
        let w = &self.s.world;
        let Some(yard) = w.building(n).filter(|b| b.kind == Kind::Digger) else { return };
        let k = self.k;
        let a = self.window(668.0, 348.0, "Bauunternehmen", "Baggerhof");
        let area = |x: f32, y: f32, width: f32, height: f32| Area::new(a.x + x * k, a.y + y * k, width * k, height * k);
        let line = |y: f32| a.y + y * k;

        // Research unlocks the conversion. Only the installed machines affect the island.
        for (x, label) in [(10.0, "Bagger"), (205.0, "Schritte/min"), (340.0, "Ladung je Fahrt"), (500.0, "Höhe ab Tal")] {
            self.text(Font::Small, a.x + x * k, line(2.0), PALE, label);
        }
        let level = yard.level;
        for i in 1..=4 {
            let m = spec(i);
            let y = 24.0 + 34.0 * f32::from(i - 1);
            let color = if i == level { GREEN } else if w.knows(m.topic) { INK } else { PALE };
            if i == level {
                self.p.fade(area(0.0, y, 668.0, 32.0), [0.15, 0.25, 0.18, 1.0], [0.08, 0.13, 0.09, 1.0]);
            }
            let row = line(y + 7.0);
            self.text(Font::Text, a.x + 10.0 * k, row, color, &say!("{} · {}", i, m.name));
            self.text(Font::Text, a.x + 205.0 * k, row, color, &format!("{}", m.steps));
            self.text(Font::Text, a.x + 340.0 * k, row, color, &say!("{} × {} Waren", m.trucks, m.capacity));
            self.text(Font::Text, a.x + 500.0 * k, row, color, &format!("-{}  ...  +{}", m.depth, m.rise));
        }
        if level < 4 {
            let next = spec(level + 1);
            self.text(Font::Text, a.x + 10.0 * k, line(173.0), GOLD, &say!("Umbau auf Stufe {}", level + 1));
            self.cost(a.x + 10.0 * k, line(200.0), next.crowns, next.goods, true);
            let button = area(436.0, 181.0, 222.0, 30.0);
            if !w.knows(next.topic) {
                self.button(button, Act::ResearchAt(next.topic), false, "Zur Forschung");
            } else {
                self.deed(button, Act::Do(Command::UpgradeDigger(n)), w.can_upgrade_digger(n), "Baggerhof ausbauen");
            }
        } else {
            self.centered(Font::Text, area(0.0, 162.0, 668.0, 58.0), GREEN, "Voll ausgebaut");
        }

        self.text(Font::Text, a.x + 10.0 * k, line(229.0), GOLD, if level == 4 { "Muldenkipper" } else { "Dampflastwagen" });
        if w.condition(n) < 100 {
            self.button(area(514.0, 225.0, 144.0, 26.0), Act::Open(Window::Maintenance(n)), false, "Wartung");
        }
        for slot in 0..spec(level).trucks {
            let y = line(259.0 + f32::from(slot) * 31.0);
            let x = a.x + 10.0 * k;
            self.text(Font::Text, x, y, PALE, &say!("Wagen {}", slot + 1));
            let Some(truck) = w.trucks().find(|t| t.yard == n && t.slot == slot) else {
                self.text(Font::Text, x + 107.0 * k, y, PALE, "Bereit zur Fahrt");
                continue;
            };
            let status = if w.now >= truck.until { "Rückfahrt" } else if truck.until - w.now <= UNLOAD { "Kippt ab" } else { "Zur Baustelle" };
            self.text(Font::Text, x + 107.0 * k, y, INK, status);
            let mut at = x + 235.0 * k;
            for (good, count) in MATERIAL.into_iter().zip(truck.load) {
                if count > 0 {
                    at += self.good(at, y, good, u16::from(count), INK, true) + 16.0 * k;
                }
            }
        }
        self.text(Font::Small, a.x + 10.0 * k, line(325.0), PALE, if level == 4 {
            "Der Kipper füllt die ganze Straße. Eine zweite Spur daneben oder ein Kipperschuppen am Ufer verhindert Staus."
        } else {
            "Ein Lager am Ufer spart Fahrzeit. Auf Straßen fahren Lastwagen doppelt so schnell."
        });
    }
}
