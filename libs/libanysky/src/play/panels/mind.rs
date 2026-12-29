//! LOTSE: what it may do, what it proposes, and the rules it keeps to.

use super::*;

const TABS: [(&str, Window); 2] = [("Aufgaben", Window::Lotse), ("Regeln", Window::Rules)];

impl Draw<'_> {
    /// Computing power at the upper right corner.
    fn thinking(&mut self, a: Area) {
        let k = self.k;
        let (gives, asks) = self.s.world.thinking();
        let x = a.x + a.w - 292.0 * k;
        let c = if asks > gives || gives == 0 { RED } else { GREEN };
        self.text(Font::Text, x, a.y + 3.0 * k, c, &format!("Rechenleistung: {asks} von {gives}"));
        self.p.bar(Area::new(x + 172.0 * k, a.y + 7.0 * k, 116.0 * k, 10.0 * k), asks as f32 / gives.max(1) as f32, c);
    }

    fn asleep(&mut self, a: Area) -> bool {
        let w = &self.s.world;
        let text = if !w.knows(crate::rules::research::Topic::Lotse) {
            "Aus keinem der alten Schränke kommt ein Laut. Baue im Kernwerk Rechenkerne und erforsche LOTSE."
        } else if w.thinking().0 == 0 {
            "LOTSE hat keinen Ort zum Denken. Baue ein Rechenwerk und versorge es mit Strom und Signaltechnikern."
        } else {
            return false;
        };
        self.p.block(self.l, Font::Text, [a.x, a.y + 44.0 * self.k], a.w, INK, text);
        true
    }

    pub(super) fn lotse(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let tired = w.knows(crate::rules::research::Topic::Lotse) && w.thinking().0 > 0 && !w.awake();
        let a = self.window(700.0, 424.0, "LOTSE", if tired { "Zu wenig Rechenleistung: LOTSE ruht." } else { "" });
        self.tabs(a, &TABS);
        self.thinking(a);
        if self.asleep(a) {
            return;
        }
        let row = 31.0 * k;
        for (i, t) in lotse::LIST.iter().enumerate() {
            let y = a.y + 36.0 * k + i as f32 * row;
            let mode = w.lotse.modes[i];
            self.text(Font::Text, a.x, y + 3.0 * k, GOLD, t.name);
            self.text(Font::Small, a.x + 82.0 * k, y + 5.0 * k, INK, t.text);
            let lamps = w.lotse.skill(i) as usize;
            for n in 0..4 {
                self.p.piece(Part::Green, [a.x + a.w - 186.0 * k + n as f32 * 13.0 * k, y + 12.0 * k], if n < lamps && mode != Mode::Off { 1.0 } else { 0.25 });
            }
            let (name, next) = match mode { Mode::Off => ("aus", Mode::Ask), Mode::Ask => ("schlägt vor", Mode::Act), Mode::Act => ("handelt", Mode::Off) };
            self.button(Area::new(a.x + a.w - 122.0 * k, y, 120.0 * k, 25.0 * k), Act::Do(Command::Allow { task: i as u8, mode: next }), mode != Mode::Off, name);
        }
        let mut y = a.y + 38.0 * k + lotse::TASKS as f32 * row;
        self.text(Font::Small, a.x, y, PALE, &format!("Jede Aufgabe braucht {} Einheiten. Die Lampen zeigen, wie gut LOTSE sie schon beherrscht. {} Taten bisher.", lotse::COST, w.lotse.deeds));
        y += 24.0 * k;
        if w.lotse.wishes.is_empty() {
            let text = if w.lotse.modes.contains(&Mode::Ask) { "Im Augenblick hat LOTSE keinen Vorschlag." } else { "»Gib mir Aufgaben, dann erinnere ich mich.«" };
            self.text(Font::Text, a.x, y, PALE, text);
        }
        for (i, wish) in w.lotse.wishes.iter().take(5).enumerate() {
            let y = y + i as f32 * 30.0 * k;
            let text = self.wish(wish);
            self.text(Font::Text, a.x, y + 3.0 * k, INK, &text);
            let x = a.x + a.w - 122.0 * k;
            self.button(Area::new(x, y, 58.0 * k, 25.0 * k), Act::Do(Command::Answer { wish: i as u8, yes: true }), true, "Ja");
            self.button(Area::new(x + 62.0 * k, y, 58.0 * k, 25.0 * k), Act::Do(Command::Answer { wish: i as u8, yes: false }), false, "Nein");
        }
    }

    /// A proposal in words.
    fn wish(&self, wish: &lotse::Wish) -> String {
        let w = &self.s.world;
        let place = w.site_of(wish.isle).place().name;
        let name = |n: u16| {
            let list = if wish.isle == w.here { &w.buildings } else { &w.isles[usize::from(wish.isle)].buildings };
            list.get(usize::from(n)).and_then(Option::as_ref).map_or(("Gebäude", true), |b| (b.kind.spec().name, b.on))
        };
        let what = match wish.what {
            Command::Switch { building } => { let (n, on) = name(building); format!("{n} {}", if on { "anhalten" } else { "wieder anschalten" }) }
            Command::Upgrade { .. } => String::from("ein Wohnhaus aufwerten"),
            Command::Trade { good, order } => match order.deal { Deal::Sell => format!("{} über {} verkaufen", good.name(), order.level), _ => format!("{} bis {} kaufen", good.name(), order.level) },
            Command::Cargo { ship, good, way } => if way == 0 { format!("Schiff {} soll {} nicht mehr laden", ship + 1, good.name()) } else { format!("Schiff {} soll {} laden", ship + 1, good.name()) },
            Command::Study(t) => format!("{} erforschen", TOPICS[t as usize].name),
            _ => String::from("etwas Neues"),
        };
        format!("{place}: {what}")
    }

    pub(super) fn rules(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(700.0, 300.0, "LOTSE", "");
        self.tabs(a, &TABS);
        self.thinking(a);
        if self.asleep(a) {
            return;
        }
        let line = |s: Site| format!("Feste Regeln für: {}. Zusammen brauchen alle Regeln {} Einheiten.", s.place().name, lotse::COST);
        self.text(Font::Small, a.x, a.y + 36.0 * k, PALE, &line(w.site));
        const STEPS: [i8; 2] = [-1, 1];
        for (i, r) in w.rules.iter().enumerate() {
            let y = a.y + 58.0 * k + i as f32 * 34.0 * k;
            let set = |rule: Rule| Act::Do(Command::Rule { n: i as u8, rule: Some(rule) });
            let high = 25.0 * k;
            let mut x = a.x;
            x += self.text(Font::Text, x, y + 3.0 * k, INK, "Wenn") + 6.0 * k;
            let good = |d: i8| goods::ALL[(r.good as usize + goods::COUNT).wrapping_add_signed(d.into()) % goods::COUNT];
            let makers: Vec<Kind> = kinds::ALL.into_iter().filter(|k| k.spec().workers > 0).collect();
            let at = makers.iter().position(|m| *m == r.kind).unwrap_or(0);
            let kind = |d: i8| makers[(at + makers.len()).wrapping_add_signed(d.into()) % makers.len()];
            let [less, more] = STEPS.map(|d| set(Rule { good: good(d), ..*r }));
            x = self.stepper(Area::new(x, y, 144.0 * k, high), less, more, r.good.name());
            self.button(Area::new(x, y, 50.0 * k, high), set(Rule { above: !r.above, ..*r }), false, if r.above { "über" } else { "unter" });
            x += 54.0 * k;
            let level = |d: i16| set(Rule { level: r.level.saturating_add_signed(d).min(2000), ..*r });
            x = self.stepper(Area::new(x, y, 92.0 * k, high), level(-10), level(10), &format!("{}", r.level));
            x += self.text(Font::Text, x, y + 3.0 * k, INK, "dann") + 6.0 * k;
            let [less, more] = STEPS.map(|d| set(Rule { kind: kind(d), ..*r }));
            x = self.stepper(Area::new(x, y, 184.0 * k, high), less, more, r.kind.spec().name);
            self.button(Area::new(x, y, 38.0 * k, high), set(Rule { on: !r.on, ..*r }), r.on, if r.on { "an" } else { "aus" });
            self.button(Area::new(x + 42.0 * k, y, 24.0 * k, high), Act::Do(Command::Rule { n: i as u8, rule: None }), false, "×");
        }
        if w.rules.len() < lotse::RULES {
            let y = a.y + a.h - 28.0 * k;
            self.button(Area::new(a.x, y, 130.0 * k, 26.0 * k), Act::Do(Command::Rule { n: w.rules.len() as u8, rule: Some(Rule::default()) }), false, "Neue Regel");
            self.text(Font::Small, a.x + 142.0 * k, y + 5.0 * k, PALE, "Ist die Bedingung nicht erfüllt, gilt das Gegenteil.");
        }
    }

    /// A value between two buttons. Returns where the next thing may stand.
    pub(super) fn stepper(&mut self, a: Area, less: Act, more: Act, text: &str) -> f32 {
        let wide = 22.0 * self.k;
        self.button(Area::new(a.x, a.y, wide, a.h), less, false, "<");
        self.centered(Font::Text, Area::new(a.x + wide, a.y, a.w - 2.0 * wide, a.h), GOLD, text);
        self.button(Area::new(a.x + a.w - wide, a.y, wide, a.h), more, false, ">");
        a.x + a.w + 4.0 * self.k
    }
}
