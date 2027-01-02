//! What the town costs and earns, and what the last year was like, with the
//! way to everything that is still to do.

use super::*;
use crate::rules::annals::{Line, Season};
use crate::rules::mood::Lack;
use crate::rules::people::needs;
use crate::rules::seasons;

/// Tasks that are shown at once.
const TASKS: usize = 5;

impl Draw<'_> {
    pub(super) fn purse(&mut self, n: u16) {
        let Some(a) = self.office(n, 358.0) else { return };
        let k = self.k;
        let w = &self.s.world;
        let line = (268.0 / (w.public_costs().count() + 2) as f32).min(23.0) * k;
        // What stands there for everybody, whether it is used or not.
        let wide = 290.0 * k;
        self.text(Font::Text, a.x, a.y, GOLD, "Laufende Kosten pro Minute");
        let mut y = a.y + 28.0 * k;
        let mut public = 0;
        for (kind, count, costs) in w.public_costs() {
            public += costs;
            self.text(Font::Text, a.x, y, INK, &format!("{} × {}", count, words::t(kind.spec().name)));
            self.number_at(a.x + wide, y, INK, costs);
            y += line;
        }
        self.text(Font::Text, a.x, y, PALE, "Alle übrigen Gebäude");
        self.number_at(a.x + wide, y, PALE, w.upkeep() - public);
        y += line;
        self.p.fill(Area::new(a.x, y + 1.0 * k, wide, 1.0 * k), GOLD);
        self.text(Font::Text, a.x, y + 6.0 * k, INK, "Zusammen");
        self.number_at(a.x + wide, y + 6.0 * k, INK, w.upkeep());
        self.p.block(self.l, Font::Small, [a.x, a.y + a.h - 56.0 * k], wide, PALE, "Ausgeschaltete Gebäude kosten nichts. Reicht das Geld nicht, beginnen keine Vorhaben, alles andere läuft weiter.");
        // The season that runs, and the last one.
        let x = a.x + 330.0 * k;
        let right = [a.x + a.w - 120.0 * k, a.x + a.w];
        let season = w.season_index() as usize;
        let past = w.annals.closed > 0;
        self.text(Font::Text, x, a.y, GOLD, "Kronen");
        self.right(Font::Text, right[0], a.y, GOLD, seasons::NAMES[season % 4]);
        if past { self.right(Font::Text, right[1], a.y, GOLD, seasons::NAMES[(season + 3) % 4]); }
        let rows = [("Abgaben", Line::Taxes, 1), ("Handel", Line::Trade, 1), ("Unterhalt", Line::Upkeep, -1), ("Vorhaben", Line::Projects, -1)];
        for (i, (name, what, sign)) in rows.into_iter().enumerate() {
            let y = a.y + (28.0 + 23.0 * i as f32) * k;
            self.text(Font::Text, x, y, INK, name);
            self.signed(right[0], y, sign * w.annals.now.of(what));
            if past { self.signed(right[1], y, sign * w.annals.past[0].of(what)); }
        }
        let y = a.y + 28.0 * k + 4.0 * line;
        self.p.fill(Area::new(x, y + 1.0 * k, a.x + a.w - x, 1.0 * k), GOLD);
        self.text(Font::Text, x, y + 6.0 * k, INK, "Saldo");
        self.signed(right[0], y + 6.0 * k, w.annals.now.balance());
        if past { self.signed(right[1], y + 6.0 * k, w.annals.past[0].balance()); }
        self.p.block(self.l, Font::Small, [x, y + 38.0 * k], a.x + a.w - x, PALE, "Bauen, Forschen und Schiffe zählen hier nicht mit.");
    }

    fn right(&mut self, font: Font, x: f32, y: f32, c: Color, text: &str) {
        let wide = self.l.width(font, words::t(text));
        self.text(font, x - wide, y, c, text);
    }
    fn number_at(&mut self, x: f32, y: f32, c: Color, n: i64) {
        self.right(Font::Text, x, y, c, &number(n));
    }
    fn signed(&mut self, x: f32, y: f32, n: i64) {
        let text = if n > 0 { format!("+{}", number(n)) } else { number(n) };
        self.right(Font::Text, x, y, if n < 0 { RED } else if n > 0 { GREEN } else { PALE }, &text);
    }

    pub(super) fn annual(&mut self, n: u16) {
        let Some(a) = self.office(n, 358.0) else { return };
        let k = self.k;
        let w = &self.s.world;
        let year = w.annals.year;
        self.text(Font::Text, a.x, a.y, GOLD, if year.is_some() { "Das letzte Jahr" } else { "Dieses Jahr bisher" });
        let y = year.unwrap_or_else(|| {
            let begun = (w.season_index() as usize % 4).min(w.annals.closed as usize);
            w.annals.past[..begun].iter().fold(w.annals.now, |sum: Season, s| sum.with(s))
        });
        let (warm, winter) = (y.of(Line::Warm), y.of(Line::Winter));
        let rows = [
            ("Wärme im Winter", if winter > 0 { say!("{} von {} Minuten", warm, winter) } else { String::from("Noch heizt niemand") }, if warm < winter { GOLD } else { GREEN }),
            ("Abschlüsse", say!("{} Kinder", 2 * y.of(Line::Graduates)), if y.of(Line::Graduates) > 0 { GREEN } else { PALE }),
            ("Krankheitsfälle", say!("{}, behandelt: {}", y.of(Line::Sick), y.of(Line::Treated)), if y.of(Line::Sick) > y.of(Line::Treated) { GOLD } else { GREEN }),
            ("Einbrüche", say!("{} versucht, {} verhindert", y.of(Line::Attempts), y.of(Line::Prevented)), if y.of(Line::Attempts) > y.of(Line::Prevented) { GOLD } else { GREEN }),
            ("Gestohlen", say!("{} Stück verloren", y.of(Line::Lost)), if y.of(Line::Lost) > 0 { RED } else { GREEN }),
            ("Saldo", say!("{} Kronen", format!("{}{}", if y.balance() > 0 { "+" } else { "" }, number(y.balance()))), if y.balance() < 0 { RED } else { GREEN }),
        ];
        for (i, (name, text, c)) in rows.into_iter().enumerate() {
            let y = a.y + (30.0 + 25.0 * i as f32) * k;
            self.text(Font::Text, a.x, y, PALE, name);
            self.text(Font::Text, a.x + 190.0 * k, y, c, &text);
        }
        let top = a.y + 192.0 * k;
        self.text(Font::Text, a.x, top, GOLD, "Was noch zu tun ist");
        let tasks = self.tasks(n);
        if tasks.is_empty() {
            self.text(Font::Text, a.x, top + 28.0 * k, GREEN, "Alles ist versorgt.");
        }
        for (i, (text, act, name)) in tasks.into_iter().take(TASKS).enumerate() {
            let y = top + (26.0 + 28.0 * i as f32) * k;
            self.p.dot([a.x + 6.0 * k, y + 10.0 * k], 4.0 * k, GOLD);
            self.text(Font::Text, a.x + 18.0 * k, y, INK, &text);
            self.button(Area::new(a.x + a.w - 136.0 * k, y - 1.0 * k, 130.0 * k, 24.0 * k), act, false, name);
        }
    }

    /// What the town still needs, each with the way there.
    fn tasks(&self, office: u16) -> Vec<(String, Act, &'static str)> {
        let w = &self.s.world;
        let mut list = Vec::new();
        let homes = || w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0);
        let heat = |level: u8| needs(level).iter().position(|t| t.0 == Good::Briquette);
        let mut cold = homes().filter(|(_, b)| heat(b.level).is_some_and(|i| b.content & 1 << i == 0));
        if let Some((n, _)) = cold.next() {
            list.push((say!("{} Häuser ohne Briketts", 1 + cold.count()), Act::GoTo(n), "Zum Haus"));
        }
        let mut waiting = homes().filter(|(_, b)| b.education.children > 0 && b.education.lessons < 2 && b.education.school.is_none());
        if let Some((n, _)) = waiting.next() {
            list.push((say!("{} Kinder ohne Schulplatz", 2 * (1 + waiting.count())), Act::GoTo(n), "Zum Haus"));
        }
        let mut ready = homes().filter(|(_, b)| b.education.children > 0 && b.education.lessons >= 2 && b.education.business.is_none());
        if let Some((n, _)) = ready.next() {
            list.push((say!("{} Gruppen suchen eine Lehrstelle", 1 + ready.count()), Act::GoTo(n), "Zum Haus"));
        }
        let lonely = w.lacking(Lack::Comfort(1)).len();
        if lonely > 0 {
            list.push((say!("{} Häuser ohne Treffpunkt", lonely), Act::Seek(Some(Lack::Comfort(1))), "Zeigen"));
        }
        if w.projects.planned.iter().all(Option::is_none) && w.season_index() % 4 == 2 {
            list.push((String::from("Für den Winter ist nichts geplant"), Act::Open(Window::Projects(office)), "Vorhaben"));
        }
        list
    }
}
