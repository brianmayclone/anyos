//! The plate of the building that is chosen.

use super::*;
use crate::rules::council;
use crate::rules::waste::{EACH, HEAP, LOAD, PLANT};

/// Jobs in the ground that are listed, the first of them.
const JOBS: usize = 6;

impl Draw<'_> {
    pub(super) fn chosen(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let Some((n, b)) = self.s.chosen.and_then(|n| Some((n, w.building(n)?))) else { return };
        let spec = b.kind.spec();
        let plan = b.plan.and_then(|i| w.plans.get(i as usize));
        let (steam, power) = (w.demand(b, false), w.demand(b, true));
        let wide = 280.0 * k;
        let house = b.kind == Kind::House;
        // Leave room for the family register even with a wish and a crane at the house.
        let line = self.high(Font::Text) + if house { 3.0 } else { 7.0 } * k;
        let trouble = goals::trouble(w, n);
        let locked = w.fusion_locked(n);
        let rows = 1.0
            + w.recipe(n).as_ref().map_or(0.0, |r| (r.takes.len() + r.gives.len()) as f32 + 1.0)
            + if house { self.house_rows(n) } else { 0.0 }
            + f32::from(u8::from(matches!(b.kind, Kind::Depot | Kind::Drones)))
            + if b.kind == Kind::Station { 7.0 } else { 0.0 }
            + f32::from(u8::from(steam > 0 || power > 0))
            + if b.kind.boils().is_some() { 3.0 } else { 0.0 };
        // A door to the window that belongs to it.
        let door = match b.kind {
            Kind::House if w.health.cases.contains_key(&n) => Some((Window::Health, "Gesundheit")),
            Kind::House if b.people > 0 => Some((Window::Education, "Familien & Bildung")),
            Kind::School => Some((Window::Classes, "Schulplätze")),
            Kind::Playground | Kind::Kindergarten => Some((Window::Education, "Familien & Bildung")),
            Kind::Drones => Some((Window::Drones(n), "Drohnen ausbauen")),
            Kind::Digger => Some((Window::Digger(n), "Bauunternehmen")),
            Kind::Council => Some((Window::Town(n), council::title(b.level))),
            Kind::Practice | Kind::Ambulance | Kind::Hospital => Some((Window::Health, "Gesundheit")),
            Kind::GuardPost | Kind::Precinct => Some((Window::Security(Some(n)), "Stadtwache")),
            Kind::Depot if w.tempting() => Some((Window::Security(Some(n)), "Bewachung")),
            Kind::Observatory => Some((Window::Observatory(n), "Sternwarte")),
            Kind::Acre | Kind::TractorYard | Kind::Pharmacy | Kind::Kitchen | Kind::Weaver => Some((Window::Crops(n), "Anbau & Rezepte")),
            Kind::RepairShop => Some((Window::Maintenance(n), "Wartung")),
            Kind::Dock => Some((Window::Trade, "Handel")),
            Kind::Printworks => Some((Window::Paper, "Inselzeitung")),
            Kind::Makerspace => Some((Window::Homes, "Erfindungen")),
            Kind::Yard => Some((Window::Ships, "Luftschiffe")),
            Kind::Lab => Some((Window::Research, "Forschung")),
            Kind::Puncher | Kind::Reader => Some((Window::Cards(0), "Lochkarten")),
            Kind::SmallReader => Some((Window::Cards(1), "Lochkarten")),
            Kind::Computer => Some((Window::Lotse, "LOTSE")),
            Kind::Pad => Some((Window::Space, "Raumfahrt")),
            _ if locked => Some((Window::Maintenance(n), "Revision auf 100 %")),
            _ if w.condition(n) < 100 => Some((Window::Maintenance(n), "Wartung")),
            _ => None,
        };
        let store = energy::store(b);
        let bonus = w.site.bonus(b.kind);
        let mut notes: Vec<String> = Vec::new();
        if bonus != 1000 && b.kind != Kind::Tank {
            notes.push(say!("Guter Standort: {} fache Leistung", format!("{}{}{}", bonus / 1000, words::comma(), bonus % 1000 / 100)));
        } else if bonus != 1000 {
            notes.push(String::from("Guter Standort: Algen gedeihen doppelt"));
        }
        if b.paused > 0 {
            notes.push(String::from(if b.paused == crate::rules::cards::STOPPED { "Angehalten von einer Lochkarte" } else if b.paused == 9 { "Angehalten von deiner Regel" } else { "Angehalten von LOTSE" }));
        }
        if matches!(b.kind, Kind::Computer | Kind::SynthHall | Kind::Fusion) {
            let (gives, asks) = w.thinking();
            notes.push(say!("Rechenleistung: {} von {} belegt", asks, gives));
        }
        if b.kind == Kind::Fusion {
            notes.push(say!("Zustand {} % · Stopp unter {} %", w.condition(n), crate::rules::maintenance::FUSION_TRIP));
        }
        if b.kind == Kind::TractorYard {
            notes.push(say!("{} von {} Äckern bestellt", b.near.len(), crate::rules::farms::FIELDS));
        }
        if w.refined(b.kind) != 1000 {
            notes.push(String::from(if b.kind == Kind::Boiler { "Erfindung: braucht 5 % weniger" } else { "Erfindung: 5 % schneller" }));
        }
        if b.kind.leisure() || b.kind.decoration() {
            notes.push(say!("Häuser in {} Feldern: {}", b.kind.reach(), w.guests(n).count()));
        }
        if let Some(plan) = plan {
            let d = plan.design;
            notes.push(say!("Tempo: {} % · Lärm: {} Felder", d.speed(), d.noise()));
            if power > 0 {
                notes.push(say!("Sturmschutz: {} %", d.shield()));
            }
        }
        let mut paper_buttons = Vec::new();
        if b.kind == Kind::Printworks {
            notes.push(say!("Erreichbare Lesekästen: {}", w.press_reach(n)));
            if w.deliveries().any(|ride| ride.press == n) {
                notes.push(String::from("Zeitungsbote unterwegs"));
            } else if w.stock[Good::Cloth as usize] < 1 {
                notes.push(String::from("Kleidung fehlt"));
            }
            let label = if w.paper.press_on { "Zustellung überall stoppen" } else { "Zustellung überall starten" };
            paper_buttons.push((Act::PaperPress, label));
        } else if b.kind == Kind::ReadingBox {
            if let Some(number) = w.box_issue(n) {
                notes.push(say!("Im Kasten: Ausgabe {}", number));
                if w.paper.issues().any(|issue| issue.number == number) {
                    paper_buttons.push((Act::BoxIssue(n), "Ausgabe lesen"));
                }
            } else {
                notes.push(String::from("Noch keine Ausgabe"));
            }
            if let Some(plea) = w.box_plea(n) {
                let ad = crate::rules::paper::Advert { site: w.site, plea };
                paper_buttons.push((Act::PaperHouse(ad), "Zum bittenden Haus"));
            }
            if let Some(arrival) = w.box_arrival(n) {
                notes.push(say!("Lieferung in {}", clock(arrival.saturating_sub(w.now))));
            } else if !w.paper.press_on {
                notes.push(String::from("Zustellung aus"));
            } else if !w.box_connected(n) {
                notes.push(String::from("Kein Weg zur Druckerei"));
            }
        }
        if b.kind == Kind::School {
            notes.push(say!("Belegt: {} von {} Plätzen", w.class_size(n), w.school_capacity(n)));
        }
        if w.trained(n) {
            notes.push(say!("Lehre: 10 % kürzer · {}", clock(b.education.until.saturating_sub(w.now))));
        }
        if b.kind == Kind::Makerspace {
            notes.push(say!("Zufriedenheit ringsum: {}", w.spirit(n)));
        }
        if let Some(deck) = crate::rules::cards::READERS.iter().position(|k| *k == b.kind) {
            notes.push(say!("Karten im Stapel: {} von {}", w.decks[deck].cards.len(), crate::rules::cards::MOST[deck]));
        }
        if b.kind == Kind::Wind && w.breeze(b) > 100 {
            notes.push(say!("Höhenwind: +{} %", w.breeze(b) - 100));
        }
        if b.kind == Kind::WaterWheel {
            notes.push(if b.fall > 0 { say!("Gefälle: {} Stufen, +{} kW", b.fall, i32::from(b.fall) * crate::rules::energy::FALL) } else { String::from("Gefälle: keines") });
        }
        if b.kind == Kind::BeamPump && w.drilled(b) {
            let (drinkers, rest) = w.drinkers(n);
            notes.push(say!("Fördert: {} von {} pro Minute", w.streams(b), w.yields(b)));
            notes.push(say!("Abnehmer: {} · Übrig: {} pro Minute", drinkers.len(), rest));
        }
        if b.kind == Kind::Acre && w.irrigated(n) {
            notes.push(String::from("Bewässert vom Bach"));
        }
        if b.kind == Kind::WasteYard {
            let living: u32 = w.round_of(n).iter().filter_map(|h| w.building(*h)).map(|h| u32::from(h.people)).sum();
            notes.push(say!("Einwohner im Gebiet: {}", living));
            notes.push(say!("Ihr Müll: {} pro Minute", (living * 2 * EACH + 500) / 1000));
            notes.push(match w.waste.vans.get(&n) {
                Some(v) if v.to.is_some() => say!("Wagen auf Tour: {} von {}", v.load / 1000, LOAD / 1000),
                Some(v) => say!("Wagen auf dem Rückweg: {} von {}", v.load / 1000, LOAD / 1000),
                None => String::from("Der Wagen steht im Hof"),
            });
            notes.push(say!("Ungetrennt: {} von {}", w.waste.raw.get(&n).map_or(0, |n| n / 1000), HEAP / 1000));
            if w.waste.over >= 1000 {
                notes.push(say!("Über den Rand gekippt: {}", w.waste.over / 1000));
            }
        }
        if b.kind == Kind::WastePlant {
            notes.push(say!("Liefert {} von {} kW Strom", w.drafts(n)[1].as_ref().map_or(0, |d| d.kw), PLANT));
        }
        if w.waste.bins.contains_key(&n) {
            notes.push(say!("Mülltonne: {} % voll", w.bin_fill(n) / 10));
            if !w.collected(n) && w.bin_fill(n) < 1000 {
                notes.push(String::from("Kein Müllwagen kommt hierher"));
            }
        }
        if house {
            self.tidy_notes(n, &mut notes);
        }
        self.health_notes(n, &mut notes);
        self.security_notes(n, &mut notes);
        if b.kind == Kind::Council {
            notes.push(say!("Kehrer unterwegs: {} von {}", w.council.sweeps.iter().flatten().count(), council::sweepers(b.level)));
            notes.push(say!("Müllhaufen: {} von {}", w.council.heaps.len(), council::HEAPS));
        }
        if b.kind == Kind::Screw {
            notes.push(say!("Oberer See: {} Felder", b.pool));
        }
        if w.view(b) > 0 {
            notes.push(say!("Aussicht: +{} Zufriedenheit", w.view(b)));
        }
        if b.kind.dynamo() {
            notes.push(say!("Leistung: {} %", b.rate / 10));
        }
        // Drones between isles, and a crane ship that waits.
        let crane = w.crane_here(false).filter(|_| b.kind.lifts());
        let over = crane.and_then(|c| w.ship(c)).map(|s| w.site_of(s.ends[usize::from(1 - s.at)]).place().name);
        let more = f32::from(u8::from(crane.is_some())) * 1.3 + if b.kind == Kind::Drones { 2.6 } else { 0.0 };
        // What the player has drawn for machines like this one.
        let jobs: Vec<(usize, &str, u32)> = w.digs.iter().enumerate().filter(|(_, d)| d.task.machine() == b.kind).map(|(i, d)| (i, d.task.name(), 100 - (w.steps_left(d) * 100 / d.whole.max(1)).min(100))).collect();
        if b.kind.digs() && !jobs.is_empty() {
            notes.push(say!("Aufträge: {}", jobs.len()));
        }
        let rows = rows + paper_buttons.len() as f32 * 1.4 + jobs.len().min(JOBS) as f32 * 1.2 + more + notes.len() as f32 + if store.is_some() { 3.0 } else { 0.0 } + if door.is_some() { 1.3 } else { 0.0 } + f32::from(u8::from(plan.is_some()));
        let better = if house { upgrade(b.level) } else { None };
        let h = self.high(Font::Title) + rows * line + 72.0 * k + if better.is_some() { line * 2.0 } else { 0.0 };
        let a = Area::new(self.width() - wide - 8.0 * k, self.head() + if house { 38.0 } else { 64.0 } * k, wide, h);
        self.plate(a);
        let x = a.x + 20.0 * k;
        let mut y = a.y + 14.0 * k;
        let speed = if let Some(most) = b.kind.boils() { w.boiler_load(n) as f32 / most as f32 } else if !b.on { 0.0 } else if w.running(b) { if spec.recipe.is_some() { f32::from(b.rate) / 1000.0 } else { 1.0 } } else { 0.0 };
        self.p.gauge([a.x + a.w - 34.0 * k, a.y + 34.0 * k], 20.0 * k, speed);
        self.text(Font::Title, x, y, GOLD, &if house { say!("Haus: {}", LEVELS[usize::from(b.level.clamp(1, 4)) - 1]) } else if b.kind == Kind::Council { String::from(council::title(b.level)) } else { String::from(spec.name) });
        y += self.high(Font::Title) + 4.0 * k;
        if let Some(plan) = plan {
            self.plan_name(x, y, wide - 40.0 * k, &plan.name);
            y += line;
        }
        match trouble {
            Some((text, good)) => {
                let t = good.map_or(String::from(text), |g| say!("{} {}", text, g.name()));
                self.text(Font::Text, x, y, if b.on || locked { RED } else { PALE }, &t);
            }
            None if b.kind == Kind::Printworks && !w.paper.press_on => { self.text(Font::Text, x, y, PALE, "Zustellung aus"); }
            None if b.kind == Kind::ReadingBox => { self.text(Font::Text, x, y, PALE, "Inselzeitung"); }
            None if house => { self.text(Font::Text, x, y, homes::feeling(b.mood.into()), homes::feeling_name(b.mood)); }
            None => { self.text(Font::Text, x, y, GREEN, "Läuft"); }
        }
        y += line;
        if let Some(r) = w.recipe(n) {
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), b.progress(w.now), [0.92, 0.64, 0.24, 1.0]);
            y += line;
            let rows = r.takes.iter().zip(b.has).map(|(t, n)| (t.0, n, wants(b.kind, t.0))).chain(r.gives.iter().zip(b.done).map(|(t, n)| (t.0, n, holds(b.kind, t.0))));
            for (good, n, most) in rows.collect::<Vec<_>>() {
                self.p.icon(good_icon(good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), 1.0);
                self.text(Font::Text, x + 26.0 * k, y, INK, good.name());
                self.text(Font::Text, x + 180.0 * k, y, PALE, &say!("{} / {}", n, most));
                y += line;
            }
        }
        if steam > 0 || power > 0 {
            let (need, name) = if power > 0 { (power, "Strom") } else { (steam, "Dampf") };
            let share = w.net_of(n, power > 0).map_or(0, |t| t.share) / 10;
            self.text(Font::Text, x, y, INK, &say!("{}: {} kW, bekommt {} %", name, need, share));
            y += line;
        }
        if let Some(most) = b.kind.boils() {
            let load = w.boiler_load(n);
            let (demand, supply) = w.net_of(n, false).map_or((0, 0), |t| (t.demand, t.supply));
            let short = demand > supply;
            self.text(Font::Text, x, y, INK, &say!("Abgerufen: {} von {} kW", load, most));
            y += line;
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), load as f32 / most as f32, if short { RED } else { GREEN });
            y += line;
            self.text(Font::Text, x, y, if short { RED } else { PALE }, &say!("Bedarf im Netz: {} von {} kW", demand, supply));
            y += line;
        }
        for note in &notes {
            self.text(Font::Text, x, y, INK, note);
            y += line;
        }
        for (act, label) in paper_buttons {
            self.button(Area::new(x, y, wide - 40.0 * k, line * 1.2), act, false, label);
            y += line * 1.4;
        }
        for (i, name, done) in jobs.into_iter().take(JOBS) {
            self.text(Font::Text, x, y + 3.0 * k, PALE, &say!("{}: {} %", name, done));
            self.button(Area::new(x + wide - 132.0 * k, y, 92.0 * k, line), Act::Do(Command::DropDig(i as u8)), false, "Absagen");
            y += line * 1.2;
        }
        if let Some((most, _)) = store {
            let flow = w.net_of(n, matches!(b.kind, Kind::Battery | Kind::Screw)).map_or(0, |t| t.flow);
            self.text(Font::Text, x, y, INK, &say!("Gespeichert: {} von {} kJ", b.charge, most));
            y += line;
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), b.charge as f32 / most.max(1) as f32, GREEN);
            y += line;
            let text = if flow > 0 { say!("Das Netz lädt mit {} kW", flow) } else if flow < 0 { say!("Das Netz entnimmt {} kW", -flow) } else { String::from("In Ruhe") };
            self.text(Font::Text, x, y, PALE, &text);
            y += line;
        }
        if matches!(b.kind, Kind::Depot | Kind::Drones) {
            let busy = b.driving();
            self.text(Font::Text, x, y, INK, &say!("{} von {} {} unterwegs", busy, b.carts.len(), if b.kind == Kind::Depot { "Karren" } else { "Drohnen" }));
            y += line;
        }
        if b.kind == Kind::Station {
            self.station(x, y, wide - 40.0 * k, line, n);
        }
        if house {
            y = self.house(x, y, wide - 40.0 * k, line, n);
        }
        if let Some(((_, until), part)) = b.raise.zip(b.raising(w.now)) {
            self.text(Font::Text, x, y, GOLD, &say!("Umbau: noch {}", clock(until.saturating_sub(w.now))));
            y += line;
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), part, [0.92, 0.64, 0.24, 1.0]);
        } else if let Some((crowns, goods, _)) = better {
            self.cost(x, y, crowns, &goods, false);
            y += line;
            if let Err(why) = w.can_upgrade(n) {
                self.text(Font::Small, x, y, PALE, why.text());
            }
        }
        if b.kind == Kind::Drones {
            self.relay(Area::new(x, y, wide - 40.0 * k, 26.0 * k), n);
        }
        let by = a.y + a.h - 42.0 * k;
        if let (Some(ship), Some(over)) = (crane, over) {
            let y = by - if door.is_some() { 64.0 } else { 32.0 } * k;
            self.button(Area::new(x, y, wide - 40.0 * k, 26.0 * k), Act::Do(Command::Hoist { ship, building: n }), false, &say!("Verladen: {}", over));
        }
        if let Some((window, name)) = door {
            let wide = if b.kind == Kind::Makerspace { (wide - 46.0 * k) / 2.0 } else { wide - 40.0 * k };
            self.button(Area::new(x, by - 32.0 * k, wide, 26.0 * k), Act::Open(window), false, name);
            if b.kind == Kind::Makerspace {
                self.button(Area::new(x + wide + 6.0 * k, by - 32.0 * k, wide, 26.0 * k), Act::Open(Window::Bench), true, "Tüftelbank");
            }
        }
        let half = (wide - 46.0 * k) / 2.0;
        if better.is_some() && b.raise.is_none() {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Upgrade, w.can_upgrade(n).is_ok(), "Aufwerten");
        } else if b.kind.switched() && !locked {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Switch, false, if b.on { "Anhalten" } else { "Anschalten" });
        }
        if b.kind != Kind::Heart {
            let remove = Area::new(x + half + 6.0 * k, by, half, 26.0 * k);
            self.button(remove, Act::Remove, false, "Abreißen");
            if self.hot(remove) && w.condition(n) < 100 {
                if let Some((money, goods)) = w.demolition_value(n) {
                    let mut quote = say!("Rückgabe bei {} % Zustand: {} Kronen", w.condition(n), money);
                    for (good, count) in goods {
                        quote.push_str(&say!(", {} {}", count, good.name()));
                    }
                    self.late = Some((a.x, by - 36.0 * k, quote));
                }
            }
        }
    }

    /// What waste does to the mood of a house, and what helps.
    fn tidy_notes(&self, n: u16, notes: &mut Vec<String>) {
        let w = &self.s.world;
        let (glad, heaps) = (w.tidiness(n).0, w.heaps_near(n));
        if glad > 0 {
            notes.push(say!("Tonne geleert: +{} Zufriedenheit", glad));
        }
        if w.waste.bins.contains_key(&n) && w.bin_fill(n) >= 1000 {
            notes.push(say!("Tonne quillt über: -{} Zufriedenheit", 4));
            notes.push(String::from(if w.collected(n) { "Ein zweiter Müllhof hilft" } else { "Ein Müllhof an der Straße hilft" }));
        }
        if heaps > 0 {
            notes.push(say!("{} Müllhaufen: -{} Zufriedenheit", heaps, 2 * heaps.min(4)));
            notes.push(String::from(match w.council_here() { None => "Ein Gemeindebüro schickt Kehrer", Some((_, b)) if b.level < 2 => "Das Rathaus schickt drei Kehrer", _ => "Die Kehrer kommen" }));
        }
    }

    /// Where the drones of this tower fly, and with what.
    fn relay(&mut self, a: Area, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let now = w.building(n).and_then(|b| b.relay);
        // Work here, then one isle after the other within reach.
        let goals: Vec<Option<u8>> = core::iter::once(None).chain((0..w.isles.len() as u8).filter(|i| w.tower_relay(n, *i).is_ok()).map(Some)).collect();
        let at = goals.iter().position(|g| *g == now.map(|r| r.0)).unwrap_or(0);
        let good = now.map_or(Good::Gear, |r| r.1);
        let go = |i: usize| Act::Do(Command::Relay { building: n, order: goals[i % goals.len()].map(|to| (to, good)) });
        let name = now.map_or(String::from("Fliegen auf dieser Insel"), |r| say!("Fliegen: {}", w.site_of(r.0).place().name));
        self.stepper(a, go(at + goals.len() - 1), go(at + 1), &name);
        let c = Area { y: a.y + 30.0 * k, ..a };
        if let Some((to, good)) = now {
            let next = |by: usize| Act::Do(Command::Relay { building: n, order: Some((to, goods::ALL[(good as usize + by) % goods::COUNT])) });
            self.stepper(c, next(goods::COUNT - 1), next(1), good.name());
        } else if goals.len() == 1 {
            self.p.block(self.l, Font::Small, [c.x, c.y], c.w, PALE, "Steht auf einer nahen Insel auch ein Drohnenturm, können sie dorthin fliegen.");
        }
    }

    /// The train on the line of this station, or those that can be bought.
    pub(super) fn station(&mut self, x: f32, y: f32, wide: f32, line: f32, n: u16) {
        let k = self.k;
        let w = &self.s.world;
        let mut y = y;
        if let Some(t) = w.line_of(n).and_then(|l| w.train(l.train?)) {
            let name = if t.large { "Große Lok" } else { "Kleine Lok" };
            let what = if !t.stands { "fährt" } else if t.shunts > 0 { "rangiert" } else { "hält" };
            self.text(Font::Text, x, y, GOLD, &say!("{} {}", name, what));
            y += line;
            self.text(Font::Text, x, y, INK, &say!("Ladung: {} von {}", t.count(), Train::space(t.large)));
            y += line;
            let mut list: Vec<(u16, Good)> = goods::ALL.into_iter().map(|g| (t.load[g as usize], g)).filter(|l| l.0 > 0).collect();
            list.sort_unstable_by(|a, b| b.cmp(a));
            for (i, (n, good)) in list.into_iter().take(6).enumerate() {
                self.good(x + (i % 2) as f32 * wide / 2.0, y + (i / 2) as f32 * line, good, n.max(2), INK, true);
            }
            y += 3.0 * line;
            self.button(Area::new(x, y, wide, 24.0 * k), Act::SellTrain, false, "Zug verkaufen");
            return;
        }
        for (large, name) in [(false, "Kleine Lok"), (true, "Große Lok")] {
            let (crowns, list) = Train::price(large);
            let why = w.can_buy_train(n, large).err();
            self.button(Area::new(x, y, wide, 24.0 * k), Act::Train(large), why.is_none(), &say!("{}, {} Waren", name, Train::space(large)));
            y += line + 6.0 * k;
            match why {
                Some(why) => { self.p.block(self.l, Font::Small, [x, y], wide, PALE, why.text()); }
                None => self.cost(x, y, crowns, list, false),
            }
            y += line;
        }
    }
}
