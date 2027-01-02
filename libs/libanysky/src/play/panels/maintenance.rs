//! The island's dispatch board. A line and a machine share the same controls.
use super::*;
use crate::play::plants::{middle, SIGN};
use crate::rules::maintenance::{output, PRICE};

const ALL: u16 = u16::MAX;

impl Draw<'_> {
    pub(super) fn repair_marks(&mut self) {
        let w = &self.s.world;
        let k = self.k;
        for n in w.repair_list() {
            let [x, z] = w.repair_position(n);
            let at = if let Some(b) = w.building(n) {
                let [x, y, z] = middle(w, b);
                [x, y + SIGN, z]
            } else {
                [x as f32 + 0.5, w.height_at(x as f32 + 0.5, z as f32 + 0.5) + 0.9, z as f32 + 0.5]
            };
            let Some([x, y]) = self.s.cam.screen(at) else { continue };
            let r = 10.0 * k;
            if x < r || y < r || x > self.p.size[0] - r || y > self.p.size[1] - r { continue; }
            let a = Area::new(x - r, y - r, 2.0 * r, 2.0 * r);
            let place = w.repair_place(n).map(|p| format!("{p}"));
            let (icon, color) = if let Some(place) = &place { (place.as_str(), GOLD) }
                else if w.repair_busy(n) { ("+", GREEN) }
                else if w.forecast_damage(n) > 0 { ("!", GOLD) }
                else if w.condition(n) < 40 || w.fusion_locked(n) { ("!", RED) } else { ("%", PALE) };
            self.p.dot([x, y], r + 2.0 * k, color);
            self.p.dot([x, y], r, [0.08, 0.07, 0.06, 1.0]);
            self.centered(Font::Text, a, color, icon);
            if self.s.tool.is_none() {
                self.spots.push((a, Act::Open(Window::Maintenance(n))));
            }
        }
        for (from, to, p) in w.repair_vehicles() {
            let x = from[0] as f32 + (to[0] - from[0]) as f32 * p + 0.5;
            let z = from[1] as f32 + (to[1] - from[1]) as f32 * p + 0.5;
            if let Some([x,y]) = self.s.cam.screen([x, 0.7, z]) {
                self.p.fill(Area::new(x - 7.0*k,y - 4.0*k,14.0*k,8.0*k), GOLD);
                for dx in [-4.0, 4.0] {
                    self.p.dot([x + dx*k, y + 4.0*k], 2.5*k, INK);
                }
            }
        }
    }

    pub(super) fn maintenance(&mut self, n: u16) {
        let w = &self.s.world;
        let k = self.k;
        let a = self.window(650.0, 380.0, "Wartung und Reparaturen", "Werkzeuge und Ersatzteile kommen aus dem Lager.");
        let (x, y) = (a.x, a.y);
        let jobs = w.repair_list();
        let shops: Vec<_> = w.all().filter(|(_, b)| b.kind == Kind::RepairShop).map(|(id,_)| id).collect();
        self.text(Font::Text, x, y, GOLD, &say!("{} Anlagen gemeldet · {} Werkstätten", jobs.len(), shops.len()));
        if n != ALL {
            self.button(Area::new(x+a.w-143.0*k, y, 143.0*k, 24.0*k), Act::Open(Window::Maintenance(ALL)), false, "Alle Aufträge");
        }
        if shops.contains(&n) {
            let label = match w.repair_mode(n) {
                1 => "Vorausschauend",
                2 => "Manuell",
                _ => "Sparsam",
            };
            self.button(Area::new(x, y+33.0*k, 160.0*k, 26.0*k), Act::Repair(n,3), true, label);
            let note = match w.repair_mode(n) {
                1 => "Ab 50 %. Zwei Werkzeuge bleiben für Notfälle.",
                2 => "Nur Aufträge vom Pult.",
                _ => "Automatisch unter 40 % Zustand.",
            };
            self.text(Font::Text, x+174.0*k, y+37.0*k, INK, note);
            if w.electric_service(n) {
                self.text(Font::Text, x, y+70.0*k, GREEN, "Elektrodienst für Windräder, Kabel, Masten und Umspannwerke bereit");
            } else {
                self.button(Area::new(x, y+66.0*k, 240.0*k, 26.0*k), Act::Repair(n,4), false, "Elektrodienst · 200 Kronen");
                self.text(Font::Text, x+252.0*k, y+70.0*k, PALE, "4 Buntmetall, 2 Werkzeuge · Signaltechnik");
            }
            if let Some((state, seconds, target)) = w.repair_status(n) {
                self.text(Font::Text, x, y+101.0*k, GOLD, &say!("{} · {} s", state, seconds));
                if target != ALL {
                    self.button(Area::new(x+195.0*k, y+97.0*k, 210.0*k, 25.0*k), Act::Open(Window::Maintenance(target)), false, w.repair_label(target));
                }
            } else {
                self.text(Font::Text, x, y+101.0*k, PALE, "Die Kolonne wartet auf einen Auftrag.");
            }
        } else if w.maintainable(n) {
            self.repair_controls(n, x, y+32.0*k);
        } else {
            self.text(Font::Text, x, y+40.0*k, INK, "Bis 50 % ist Wartung möglich. Unter 40 % sinkt die Leistung.");
            self.text(Font::Text, x, y+70.0*k, PALE, "Eine Werkstatt braucht eine Straße zum Lager und zum Ziel.");
            self.text(Font::Text, x, y+100.0*k, GREEN, "Für Masten und Umspannwerke braucht jeder Dienst Fachpersonal.");
        }
        let line = 33.0*k;
        let page = self.pages(a, jobs.len().max(1).div_ceil(6));
        for (i, &id) in jobs.iter().skip(6 * page).take(6).enumerate() {
            let row = y+(139.0 + 33.0*i as f32)*k;
            let [px,py] = w.repair_position(id);
            let title = say!("{} ({}, {})", w.repair_label(id), px, py);
            self.button(Area::new(x, row, 258.0*k, line-6.0*k), Act::Open(Window::Maintenance(id)), id == n, &title);
            let health = w.condition(id);
            self.text(Font::Text, x+274.0*k, row+4.0*k, if health < 40 || w.fusion_locked(id) { RED } else { GOLD }, &format!("{} %", health));
            let reason = if let Err(Refused::Electricians(voltage)) = w.check_repair_crew(id) {
                use crate::rules::island::{HIGH, MEDIUM};
                let level = match voltage { HIGH => 3, MEDIUM => 2, _ => 1 };
                say!("Fehlt: {}", crate::rules::people::LEVELS[level])
            } else if let Some((state, seconds, _)) = w.repair_status(id) {
                say!("{} · {} s", state, seconds)
            } else if w.forecast_damage(id) > 0 {
                say!("Sturm: -{} Punkte", w.forecast_damage(id))
            } else if let Err(why) = w.repair_eta(id) {
                match why {
                    Refused::Missing(g) => say!("Fehlt: {}", g.name()),
                    Refused::NoTrack => String::from("Kein Zugang oder Dienst"),
                    _ => String::from(why.text()),
                }
            } else { String::from("Kolonne bereit") };
            self.text(Font::Text, x+343.0*k, row+4.0*k, INK, &reason);
            if w.building(id).is_some() {
                self.button(Area::new(x+562.0*k,row,74.0*k,line-6.0*k), Act::GoTo(id), false, "Zum Ort");
            }
        }
        if jobs.is_empty() {
            self.text(Font::Text, x, y+163.0*k, GREEN, "Alle Anlagen in Ordnung.");
        }
        let foot = y + a.h - 22.0*k;
        for (i, &id) in shops.iter().take(3).enumerate() {
            let label = say!("Werkstatt {}", i+1);
            self.button(Area::new(x+i as f32*136.0*k,foot,130.0*k,24.0*k), Act::Open(Window::Maintenance(id)), n == id, &label);
        }
    }

    fn repair_controls(&mut self, n: u16, x: f32, y: f32) {
        let w = &self.s.world;
        let k = self.k;
        let health = w.condition(n);
        let expected = health.saturating_sub(w.forecast_damage(n));
        let locked = w.fusion_locked(n);
        if locked {
            self.text(Font::Text, x, y, RED, &say!("{} · Zustand {} % · Revision auf 100 % erforderlich", w.repair_label(n), health));
        } else {
            self.text(Font::Text, x, y, GOLD, &say!("{} · Zustand {} % · Leistung {} %", w.repair_label(n), health, output(health)));
        }
        if w.forecast_damage(n) > 0 {
            self.text(Font::Text, x, y+22.0*k, RED, &say!("Nach Sturm: {} % Zustand, {} % Leistung", expected, output(expected)));
        } else if let Some(g) = w.repair_part(n) {
            self.text(Font::Text, x, y+22.0*k, INK, &say!("1 Werkzeug und 1 {} für 45 s Arbeit", g.name()));
        } else {
            self.text(Font::Text, x, y+22.0*k, INK, "Wartung kostet 1 Werkzeug und 20 s Arbeit.");
        }
        if let Err(why) = w.check_repair_crew(n) {
            self.text(Font::Text, x, y+50.0*k, RED, why.text());
            return;
        }
        if let Some(place) = w.repair_place(n) {
            self.text(Font::Text, x, y+50.0*k, GREEN, &say!("Fremddienst bestellt · Platz {} · da in {} s", place, w.call_eta(n).div_ceil(1000)));
            self.button(Area::new(x+428.0*k,y+47.0*k,208.0*k,26.0*k), Act::Repair(n,5), false, "Abbestellen · 120 zurück");
            return;
        }
        if w.repair_busy(n) || health > 50 { return; }
        let eta = w.repair_eta(n);
        let own = eta.map_or_else(|_| String::from("Werkstatt"), |ms| say!("Werkstatt · {} s Anfahrt", ms/1000));
        self.deed(Area::new(x,y+47.0*k,205.0*k,26.0*k), Act::Repair(n,0), eta.map(|_| ()), &own);
        let afford = if w.crowns < PRICE { Err(Refused::Crowns) } else { Ok(()) };
        self.deed(Area::new(x+213.0*k,y+47.0*k,207.0*k,26.0*k), Act::Repair(n,1), afford, "Fremddienst · 120 Kronen");
        if health < 40 {
            self.button(Area::new(x+428.0*k,y+47.0*k,208.0*k,26.0*k), Act::Repair(n,2), false, "Behelf · 2 min auf 40 %");
        }
        self.text(Font::Small, x, y+80.0*k, PALE, &say!("Fremddienst in {} s da. Danach bleiben {} Kronen.", w.call_eta(n).div_ceil(1000), number(w.crowns - PRICE)));
    }
}
