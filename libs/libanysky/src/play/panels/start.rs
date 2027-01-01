//! The start screen, the menu, saved games and settings.

use super::*;
use crate::view::sign;

/// Where the machine at the left begins.
fn left(size: [f32; 2], k: f32) -> f32 {
    (size[0] * 0.06).max(16.0 * k)
}
/// Where the name of the game hangs, if there is room for it beside the machine.
pub fn sign_place(size: [f32; 2], k: f32) -> Option<Area> {
    let x = left(size, k) + 348.0 * k + 24.0 * k;
    let w = size[0] - x - 24.0 * k;
    let h = (w * sign::HIGH / sign::WIDE).min(size[1] * 0.52);
    (w >= 420.0 * k).then(|| Area::new(x, 14.0 * k, w, h))
}

impl Draw<'_> {
    /// The machine at the left: the name of the game and where to go.
    pub(super) fn start(&mut self) {
        let k = self.k;
        let named = sign_place(self.p.size, k).is_none();
        // Without the large name there is a small one in the machine.
        let top = if named { 100.0 * k } else { 0.0 };
        let (w, h) = (348.0 * k, 370.0 * k + top);
        let a = Area::new(left(self.p.size, k), floor((self.p.size[1] - h) / 2.0), w, h);
        self.p.fill(Area::new(a.x + 6.0 * k, a.y + 8.0 * k, a.w, a.h), [0.0, 0.0, 0.0, 0.45]);
        self.p.iron(a.inner(3.0 * k));
        self.spots.push((a, Act::Nothing));
        for x in [a.x + 8.0 * k, a.x + a.w - 22.0 * k] {
            self.p.part(Part::Patina, Area::new(x, a.y + 26.0 * k + top, 14.0 * k, a.h - 50.0 * k - top), 0.95);
        }
        if named {
            let sign = Area::new(a.x + 22.0 * k, a.y + 20.0 * k, a.w - 44.0 * k, 88.0 * k);
            self.p.glass(sign.inner(2.0 * k));
            self.p.frame(sign, false);
            // The letters glow like the wire of a tube that is not quite steady.
            let glow = 0.92 + 0.08 * sin(self.s.clock * 3.1) * sin(self.s.clock * 7.3);
            let wide = self.l.width(Font::Huge, "anySky");
            let (x, y) = (sign.x + (sign.w - wide) / 2.0, sign.y + (sign.h - self.high(Font::Huge)) / 2.0);
            for d in [2.0, 1.0] {
                self.text(Font::Huge, x + d * k, y + d * k, [0.55, 0.22, 0.05, 0.5], "anySky");
            }
            self.text(Font::Huge, x, y, [glow, 0.74 * glow, 0.36 * glow, 1.0], "anySky");
        }
        self.centered(Font::Small, Area::new(a.x, a.y + 10.0 * k + top, a.w, 20.0 * k), PALE, "Dampf, Inseln und eine alte Stimme");

        let last = self.s.shelf.cards.iter().find(|c| !c.broken).map(|c| say!("{}, {}", c.name, shelf::ago(self.s.shelf.now().saturating_sub(c.stamp))));
        let (bw, bh) = (a.w - 76.0 * k, 36.0 * k);
        let mut y = a.y + 40.0 * k + top;
        if let Some(last) = &last {
            let b = Area::new(a.x + 38.0 * k, y, bw, 46.0 * k);
            self.button(b, Act::Continue, true, "");
            self.centered(Font::Title, Area { h: 28.0 * k, ..b }, [0.10, 0.06, 0.03, 1.0], "Weiterspielen");
            self.centered(Font::Small, Area { y: b.y + 24.0 * k, h: 18.0 * k, ..b }, [0.24, 0.15, 0.07, 1.0], last);
            y += 54.0 * k;
        }
        for (text, act) in [
            ("Neues Spiel", Act::Open(Window::New)),
            ("Spielstände", Act::Open(Window::Saves)),
            ("Einstellungen", Act::Open(Window::Settings)),
            ("Bedienung", Act::Open(Window::Help)),
            ("Beenden", Act::Leave(Leave::Quit)),
        ] {
            self.button(Area::new(a.x + 38.0 * k, y, bw, bh), act, last.is_none() && act == Act::Open(Window::New), text);
            y += bh + 7.0 * k;
        }
        for (part, x, y) in [(Part::Gear, 46.0, 38.0), (Part::Small, 88.0, 28.0), (Part::Gear, 302.0, 38.0), (Part::Small, 260.0, 28.0)] {
            self.p.piece(part, [a.x + x * k, a.y + a.h - y * k], 0.95);
        }
        self.p.vessel([a.x + a.w / 2.0, a.y + a.h - 30.0 * k], 120.0 * k, self.s.clock);
        self.p.frame(a, true);
    }

    pub(super) fn menu(&mut self) {
        let k = self.k;
        let list = [
            ("Weiterspielen", Act::Close),
            ("Sichern", Act::Keep),
            ("Spielstände", Act::Open(Window::Saves)),
            ("Einstellungen", Act::Open(Window::Settings)),
            ("Bedienung", Act::Open(Window::Help)),
            ("Zum Startbildschirm", Act::Leave(Leave::Title)),
            ("Beenden", Act::Leave(Leave::Quit)),
        ];
        let a = self.window(360.0, 36.0 + list.len() as f32 * 39.0, "Menü", "");
        let name = self.s.name.clone();
        self.centered(Font::Text, Area::new(a.x, a.y, a.w, 26.0 * k), GOLD, &name);
        for (i, (text, act)) in list.into_iter().enumerate() {
            self.button(Area::new(a.x + 40.0 * k, a.y + 34.0 * k + i as f32 * 39.0 * k, a.w - 80.0 * k, 32.0 * k), act, i == 0, text);
        }
    }

    /// A line in which a name is written.
    pub(super) fn field(&mut self, a: Area) {
        let k = self.k;
        self.p.fill(a, [0.02, 0.05, 0.05, 1.0]);
        self.p.frame(a, false);
        self.spots.push((a, Act::Nothing));
        let text = self.s.field.clone();
        let y = a.y + (a.h - self.high(Font::Text)) / 2.0;
        if self.s.fresh {
            self.p.fill(Area::new(a.x + 10.0 * k, y - 2.0 * k, self.l.wide(Font::Text, &text) + 4.0 * k, self.high(Font::Text) + 4.0 * k), [0.12, 0.38, 0.22, 1.0]);
        }
        let wide = self.p.typed(self.l, Font::Text, [a.x + 12.0 * k, y], GREEN, &text);
        if (self.s.clock * 2.0) as i32 % 2 == 0 {
            self.p.fill(Area::new(a.x + 13.0 * k + wide, y, 2.0 * k, self.high(Font::Text)), GREEN);
        }
    }

    pub(super) fn new_game(&mut self) {
        let k = self.k;
        let a = self.window(460.0, 236.0, "Neues Spiel", "");
        self.text(Font::Text, a.x, a.y + 2.0 * k, GOLD, "Name");
        self.field(Area::new(a.x, a.y + 24.0 * k, a.w, 32.0 * k));
        self.text(Font::Text, a.x, a.y + 74.0 * k, GOLD, "Himmel");
        let sky = say!("Nr. {}", format!("{:06}", self.s.sky));
        self.text(Font::Text, a.x + 76.0 * k, a.y + 74.0 * k, INK, &sky);
        self.button(Area::new(a.x + a.w - 150.0 * k, a.y + 70.0 * k, 150.0 * k, 26.0 * k), Act::OtherSky, false, "Ein anderer");
        self.p.block(self.l, Font::Small, [a.x, a.y + 106.0 * k], a.w, PALE, "Er bestimmt die Form der Inseln, den Wind und die Stürme.");
        self.p.block(self.l, Font::Text, [a.x, a.y + 136.0 * k], a.w, INK, "Du beginnst mit 1500 Kronen, einem Lager und einem Schwebekern, der aus gutem Grund noch schlägt.");
        self.button(Area::new(a.x + a.w / 2.0 - 90.0 * k, a.y + a.h - 34.0 * k, 180.0 * k, 32.0 * k), Act::Begin, true, "Beginnen");
    }

    pub(super) fn saves(&mut self) {
        let k = self.k;
        let note = if self.s.title { "" } else { "Das laufende Spiel wird vorher gesichert." };
        let a = self.window(700.0, 444.0, "Spielstände", note);
        const PAGE: usize = shelf::PAGE;
        let cards = self.s.shelf.cards.clone();
        let now = self.s.shelf.now();
        let row = 54.0 * k;
        let page = self.pages(Area::new(a.x, a.y, a.w, a.h - 72.0 * k), cards.len().div_ceil(PAGE));
        if cards.is_empty() {
            self.text(Font::Text, a.x, a.y + 6.0 * k, PALE, "Noch gibt es keine Spielstände.");
        }
        for (i, card) in cards.iter().skip(page * PAGE).take(PAGE).enumerate() {
            let c = Area::new(a.x, a.y + i as f32 * row, a.w, row - 5.0 * k);
            let on = self.s.row == Some(card.id);
            let hot = self.hot(c);
            self.p.button(c, hot, on);
            let (ink, pale) = if on { ([0.10, 0.06, 0.03, 1.0], [0.24, 0.15, 0.07, 1.0]) } else { (INK, PALE) };
            let x = c.x + 16.0 * k;
            self.text(Font::Title, x, c.y + 5.0 * k, if card.broken && !on { RED } else { ink }, &card.name);
            let text = if card.broken {
                say!("Datei {}: beschädigt oder aus einer neueren Version. Sie bleibt, wie sie ist.", card.id)
            } else {
                say!("{} Kronen, {} Bewohner, {}, {} gespielt", number(card.crowns), card.people, shelf::places(card.isles), clock(card.played))
            };
            self.text(Font::Small, x, c.y + 28.0 * k, pale, &text);
            let runs = self.s.game == Some(card.id) && !self.s.title;
            let when = if card.broken { String::new() } else if runs { String::from("läuft gerade") } else { shelf::ago(now.saturating_sub(card.stamp)) };
            let wide = self.l.width(Font::Text, &when);
            self.text(Font::Text, c.x + c.w - wide - 16.0 * k, c.y + 7.0 * k, ink, &when);
            self.spots.push((c, Act::Row(card.id)));
        }
        let some = cards.iter().find(|c| Some(c.id) == self.s.row);
        let good = some.is_some_and(|c| !c.broken);
        // Above what is done with the chosen game, below it all the rest.
        let (mut one, mut all) = (Vec::new(), Vec::new());
        if good {
            one.extend([("Laden", Act::Load), ("Umbenennen", Act::Rename), ("Exportieren", Act::Export)]);
        }
        if some.is_some() {
            one.push(("Löschen", Act::Delete));
        }
        if !self.s.title {
            all.extend([("Sichern", Act::Keep), ("Kopie anlegen", Act::Copy)]);
        }
        all.extend([("Importieren", Act::Import), ("Zurück", Act::Close)]);
        let wide = a.w / 4.0;
        for (list, up) in [(one, 62.0), (all, 30.0)] {
            for (i, (text, act)) in list.into_iter().enumerate() {
                self.button(Area::new(a.x + i as f32 * wide, a.y + a.h - up * k, wide - 5.0 * k, 28.0 * k), act, act == Act::Load, text);
            }
        }
    }

    pub(super) fn rename(&mut self) {
        let k = self.k;
        let a = self.window(420.0, 112.0, "Umbenennen", "");
        self.field(Area::new(a.x, a.y + 8.0 * k, a.w, 32.0 * k));
        let half = a.w / 2.0;
        self.button(Area::new(a.x, a.y + a.h - 34.0 * k, half - 4.0 * k, 30.0 * k), Act::Named, true, "Übernehmen");
        self.button(Area::new(a.x + half + 4.0 * k, a.y + a.h - 34.0 * k, half - 4.0 * k, 30.0 * k), Act::Close, false, "Zurück");
    }

    pub(super) fn settings(&mut self) {
        let k = self.k;
        let list = settings::ALL;
        let a = self.window(620.0, list.len() as f32 * 38.0 + 40.0, "Einstellungen", "");
        for (i, s) in list.into_iter().enumerate() {
            let y = a.y + i as f32 * 38.0 * k;
            self.text(Font::Text, a.x, y, GOLD, s.name());
            self.text(Font::Small, a.x, y + 17.0 * k, PALE, s.text());
            let c = Area::new(a.x + a.w - 280.0 * k, y + 3.0 * k, 280.0 * k, 27.0 * k);
            let word = self.s.settings.word(s);
            if matches!(s, Setting::Sound | Setting::Music) {
                // A row of lamps, one for each step.
                let v = usize::from(self.s.settings.get(s));
                self.button(Area { w: 26.0 * k, ..c }, Act::Set(s, -1), false, "<");
                for n in 0..10 {
                    let lamp = [c.x + 44.0 * k + n as f32 * 18.0 * k, c.y + c.h / 2.0];
                    self.p.piece(if n < 7 { Part::Green } else { Part::Amber }, lamp, if n < v { 1.0 } else { 0.25 });
                    let spot = Area::new(lamp[0] - 9.0 * k, c.y, 18.0 * k, c.h);
                    self.spots.push((spot, Act::Set(s, n as i8 + 1 - v as i8)));
                }
                self.centered(Font::Text, Area::new(c.x + 218.0 * k, c.y, 34.0 * k, c.h), if v == 0 { PALE } else { INK }, word);
                self.button(Area::new(c.x + c.w - 26.0 * k, c.y, 26.0 * k, c.h), Act::Set(s, 1), false, ">");
            } else {
                self.stepper(c, Act::Set(s, -1), Act::Set(s, 1), word);
            }
        }
        self.button(Area::new(a.x + a.w / 2.0 - 70.0 * k, a.y + a.h - 30.0 * k, 140.0 * k, 28.0 * k), Act::Close, true, "Fertig");
    }

    pub(super) fn sure(&mut self, what: Sure) {
        let k = self.k;
        let (title, text, yes) = match what {
            Sure::Delete(id) => {
                let name = self.s.shelf.cards.iter().find(|c| c.id == id).map_or("", |c| c.name.as_str());
                ("Löschen", say!("Soll der Spielstand »{}« für immer gelöscht werden?", name), "Löschen")
            }
            Sure::Leave(_) => ("Nicht gesichert", String::from("Das Spiel konnte nicht gesichert werden. Vielleicht ist kein Platz mehr frei. Wer jetzt geht, verliert alles seit der letzten Sicherung."), "Trotzdem gehen"),
        };
        let a = self.window(440.0, 128.0, title, "");
        self.p.block(self.l, Font::Text, [a.x, a.y + 4.0 * k], a.w, INK, &text);
        let half = a.w / 2.0;
        self.button(Area::new(a.x, a.y + a.h - 32.0 * k, half - 4.0 * k, 30.0 * k), Act::Sure(what), false, yes);
        self.button(Area::new(a.x + half + 4.0 * k, a.y + a.h - 32.0 * k, half - 4.0 * k, 30.0 * k), Act::Close, true, "Zurück");
    }
}
