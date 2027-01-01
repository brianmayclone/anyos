//! The four airframes in one tower can have different rotors, holds and routes.
use super::*;
use crate::rules::carts::Trip;
use crate::rules::drones::spec;

impl Draw<'_> {
    pub(super) fn drones(&mut self, n: u16) {
        let w = &self.s.world;
        let Some(tower) = w.building(n).filter(|b| b.kind == Kind::Drones) else {
            return;
        };
        let k = self.k;
        let a = self.window(706.0, 396.0, "Drohnen ausbauen", "Drohnenturm");
        let area = |x: f32, y: f32, width: f32, height: f32| Area::new(a.x + x * k, a.y + y * k, width * k, height * k);
        self.text(
            Font::Text,
            a.x,
            a.y + 5.0 * k,
            GOLD,
            &say!("Erforscht bis Stufe {}", w.drone_level()),
        );
        if let Some((to, _)) = tower.relay {
            let site = w.site_of(to);
            self.text(
                Font::Text,
                a.x + 202.0 * k,
                a.y + 5.0 * k,
                INK,
                &say!("{} · {} m", site.place().name, w.site.far(site) * 100),
            );
        }
        if w.condition(n) < 100 {
            self.button(area(562.0, 0.0, 144.0, 26.0), Act::Open(Window::Maintenance(n)), false, "Wartung");
        }

        for (slot, drone) in tower.carts.iter().enumerate() {
            let slot = slot as u8;
            let level = drone.drone_level;
            let model = spec(level);
            let y = 34.0 + 82.0 * f32::from(slot);
            self.p
                .fade(area(0.0, y, 706.0, 77.0), [0.20, 0.15, 0.105, 1.0], [0.10, 0.08, 0.06, 1.0]);
            let line = |dy: f32| a.y + (y + dy) * k;
            let left = a.x + 12.0 * k;
            self.text(Font::Text, left, line(7.0), GOLD, &say!("Drohne {} · Stufe {}", slot + 1, level));
            let (status, color) = match drone.trip {
                Trip::Out => ("Hinflug", INK),
                Trip::Back => ("Rückflug", INK),
                Trip::Idle if !w.flies(n) => ("Am Boden", PALE),
                Trip::Idle if tower.relay.is_some_and(|(to, _)| w.site.far(w.site_of(to)) > w.drone_leap(level)) => {
                    ("Ziel zu weit entfernt", RED)
                }
                Trip::Idle => ("Startbereit", GREEN),
            };
            self.text(Font::Small, left, line(30.0), color, status);
            if let Some((good, count)) = drone.load {
                self.good(left, line(50.0), good, count, INK, true);
            }

            // Compare installed equipment with the next design, including satellite bonuses.
            let next = (level < 4).then(|| spec(level + 1));
            let value = |current: u64, future: u64| {
                if next.is_some() {
                    format!("{current} → {future}")
                } else {
                    format!("{current}")
                }
            };
            let target = next.unwrap_or(model);
            let capacity = value(model.capacity.into(), target.capacity.into());
            let speed = value(model.glide, target.glide);
            let local = value(w.drone_range(level) as u64, w.drone_range(level + 1) as u64);
            let far = value(w.drone_leap(level) * 100, w.drone_leap(level + 1) * 100);
            let x = a.x + 193.0 * k;
            self.text(Font::Small, x, line(8.0), INK, &say!("{} Waren · {} ms/Feld", capacity, speed));
            self.text(Font::Small, x, line(30.0), INK, &say!("Umkreis: {} Felder", local));
            self.text(Font::Small, x, line(52.0), INK, &say!("Inselflug: {} m", far));

            let x = a.x + 450.0 * k;
            let Some(next) = next else {
                self.centered(Font::Text, area(438.0, y, 268.0, 77.0), GREEN, "Voll ausgebaut");
                continue;
            };
            self.text(Font::Small, x, line(6.0), GOLD, TOPICS[next.topic as usize].name);
            if drone.refit {
                self.text(Font::Text, x, line(32.0), GREEN, "Umbau bei Rückkehr");
                continue;
            }
            self.cost(x, line(25.0), next.crowns, next.goods, false);
            let button = area(450.0, y + 46.0, 244.0, 26.0);
            if level >= w.drone_level() {
                self.button(button, Act::DroneResearch(next.topic), false, "Zur Forschung");
            } else {
                let action = Act::Do(Command::UpgradeDrone { building: n, slot });
                self.deed(
                    button,
                    action,
                    w.can_upgrade_drone(n, slot),
                    &say!("Ausbauen auf Stufe {}", level + 1),
                );
            }
        }
        self.text(
            Font::Small,
            a.x,
            a.y + 369.0 * k,
            PALE,
            "Bei laufenden Flügen werden die Teile sofort bezahlt und nach der Landung eingebaut.",
        );
    }
}
