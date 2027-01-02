//! How the people of this isle are: how content, what they miss, what they
//! wish for and what they have invented.

use super::*;
use crate::play::plants::{middle, SIGN};
use crate::rules::ideas::{self, IDEAS};
use crate::rules::mood::{comforts, Lack, COMFORTS, FINE, LIFT};

/// The colour of a mood.
pub(super) fn feeling(mood: u32) -> Color {
    if mood >= u32::from(LIFT) { GREEN } else if mood >= 40 { GOLD } else { RED }
}
pub(super) fn feeling_name(mood: u8) -> &'static str {
    if mood >= FINE { "Glücklich" } else if mood >= LIFT { "Zufrieden" } else if mood >= 40 { "Es geht so" } else { "Unzufrieden" }
}

impl Draw<'_> {
    pub(super) fn homes(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(700.0, 355.0, "Bewohner", "");
        let half = (a.w - 24.0 * k) / 2.0;
        let line = 24.0 * k;
        let houses = w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).count();

        self.text(Font::Text, a.x, a.y, GOLD, &say!("Zufriedenheit: {}", w.site.place().name));
        let mut y = a.y + line;
        for (name, (people, mood)) in LEVELS.iter().zip(w.moods()).filter(|l| l.1 .0 > 0) {
            self.text(Font::Text, a.x, y, INK, &say!("{} {}", people, name));
            self.p.bar(Area::new(a.x + 150.0 * k, y + 4.0 * k, half - 196.0 * k, 10.0 * k), mood as f32 / 100.0, feeling(mood));
            self.text(Font::Text, a.x + half - 36.0 * k, y, feeling(mood), &format!("{}", mood));
            y += line;
        }
        if houses == 0 {
            self.text(Font::Text, a.x, y, PALE, "Hier wohnt noch niemand.");
        }

        self.text(Font::Text, a.x, a.y + 5.15 * line, GOLD, &say!("{} Kinder auf der Insel", w.children()));
        self.button(Area::new(a.x + half - 148.0 * k, a.y + 5.0 * line, 148.0 * k, 24.0 * k), Act::Open(Window::Education), false, "Familien & Bildung");
        let mut y = a.y + 6.6 * line;
        self.text(Font::Text, a.x, y, GOLD, "Was am meisten fehlt");
        y += line;
        let missing = self.missing();
        for (count, lack) in missing.iter().take(6) {
            self.text(Font::Text, a.x, y, INK, lack.name());
            let text = say!("in {} von {} Häusern", count, houses);
            let wide = self.l.width(Font::Text, &text) + 14.0 * k;
            self.button(Area::new(a.x + 143.0 * k, y - 2.0 * k, wide, 22.0 * k), Act::Seek(Some(*lack)), false, &text);
            y += line;
        }
        if missing.is_empty() && houses > 0 {
            self.text(Font::Text, a.x, y, GREEN, "Es fehlt an nichts.");
        }

        let x = a.x + half + 24.0 * k;
        self.plea(Area::new(x, a.y, half, 5.0 * line));
        self.workshop(Area::new(x, a.y + 5.6 * line, half, a.h - 5.6 * line));
    }

    /// Goods and comforts by the number of houses without them.
    fn missing(&self) -> Vec<(usize, Lack)> {
        let w = &self.s.world;
        let mut list: Vec<(usize, Lack)> = Vec::new();
        for lack in w.all().flat_map(|(n, _)| w.lacks(n)) {
            match list.iter_mut().find(|l| l.1 == lack) {
                Some(l) => l.0 += 1,
                None => list.push((1, lack)),
            }
        }
        list.sort_by(|a, b| b.0.cmp(&a.0));
        list
    }

    /// A sign above every house that goes without what is sought.
    pub(super) fn marks(&mut self, lack: Lack) {
        let k = self.k;
        let w = &self.s.world;
        let r = (13.0 + 1.5 * sin(self.s.clock * 4.0)) * k;
        for n in w.lacking(lack) {
            let Some(b) = w.building(n) else { continue };
            let [x, y, z] = middle(&self.s.world, b);
            let Some([x, y]) = self.s.cam.screen([x, y + SIGN, z]) else { continue };
            let size = self.p.size;
            if x < r || y < r || x > size[0] - r || y > size[1] - r {
                continue;
            }
            let a = Area::new(x - 13.0 * k, y - 13.0 * k, 26.0 * k, 26.0 * k);
            self.p.dot([x, y], r + 2.5 * k, if self.hot(a) { GOLD } else { RED });
            self.p.dot([x, y], r, [0.07, 0.06, 0.05, 1.0]);
            match lack {
                Lack::Good(good) => self.p.icon(good_icon(good), a.inner(3.0 * k), 1.0),
                Lack::Comfort(c) => match COMFORTS[usize::from(c)].place {
                    Some(kind) => self.p.icon(kind_icon(kind), a.inner(2.0 * k), 1.0),
                    None => self.centered(Font::Title, a, RED, "!"),
                },
            }
            // With a tool in hand the click belongs to the ground.
            if self.s.tool.is_none() {
                self.spots.push((a, Act::GoTo(n)));
            }
        }
    }

    /// What is sought, where the next goal stands otherwise.
    pub(super) fn sought(&mut self, lack: Lack, stock_width: f32) {
        let k = self.k;
        let count = self.s.world.lacking(lack).len();
        let wide = (self.width() - stock_width - 330.0 * k).clamp(200.0 * k, 300.0 * k);
        let text = if count > 0 { "Klick auf ein Haus zeigt, woran es liegt." } else { "Es fehlt in keinem Haus mehr." };
        let mut probe = Plates::new(self.p.size, k);
        let high = probe.block(self.l, Font::Small, [0.0; 2], wide - 34.0 * k, INK, text);
        let line = self.high(Font::Text);
        let a = Area::new(14.0 * k + stock_width, self.head() + 8.0 * k, wide, 2.0 * line + high + 64.0 * k);
        self.plate(a);
        let x = a.x + 18.0 * k;
        self.text(Font::Text, x, a.y + 12.0 * k, GOLD, &say!("Es fehlt: {}", lack.name()));
        self.text(Font::Text, x, a.y + 14.0 * k + line, if count > 0 { INK } else { GREEN }, &say!("Betroffene Häuser: {}", count));
        self.p.block(self.l, Font::Small, [x, a.y + 18.0 * k + 2.0 * line], a.w - 34.0 * k, PALE, text);
        self.button(Area::new(x, a.y + a.h - 36.0 * k, 84.0 * k, 25.0 * k), Act::Seek(None), false, "Fertig");
    }

    fn plea(&mut self, a: Area) {
        let k = self.k;
        let w = &self.s.world;
        self.text(Font::Text, a.x, a.y, GOLD, "Wunsch");
        let y = a.y + 24.0 * k;
        if let Some(p) = w.plea.filter(|p| p.until > w.now) {
            let wish = p.wish();
            self.good(a.x, y, wish.good, wish.count, INK, true);
            let next = y + 22.0 * k;
            self.text(Font::Text, a.x, next, INK, wish.what);
            self.text(Font::Small, a.x, next + 23.0 * k, PALE, &say!("Noch {}. Ein Fest macht alle Häuser ringsum zufriedener.", clock(p.until - w.now)));
            let why = if w.stock[wish.good as usize] >= i32::from(wish.count) { Ok(()) } else { Err(Refused::Missing(wish.good)) };
            let by = next + 44.0 * k;
            self.deed(Area::new(a.x, by, 130.0 * k, 26.0 * k), Act::Do(Command::Grant), why, "Erfüllen");
            self.button(Area::new(a.x + 136.0 * k, by, 110.0 * k, 26.0 * k), Act::GoTo(p.house), false, "Zum Haus");
        } else if let Some(f) = w.feast.filter(|f| f.until > w.now) {
            self.text(Font::Text, a.x, y, GREEN, &say!("Es wird gefeiert, noch {}.", clock(f.until - w.now)));
            self.button(Area::new(a.x, y + 28.0 * k, 110.0 * k, 26.0 * k), Act::GoTo(f.house), false, "Zum Fest");
        } else if w.wants_office() {
            self.text(Font::Text, a.x, y, INK, "ein Gemeindebüro für die Insel");
            self.button(Area::new(a.x, y + 28.0 * k, 130.0 * k, 26.0 * k), Act::Pick(Tool::Build(Kind::Council)), true, "Bauen");
        } else {
            self.p.block(self.l, Font::Small, [a.x, y], a.w, PALE, "Gerade wünscht sich niemand etwas Besonderes.");
        }
    }

    /// The bar of the makerspaces, or the ideas to choose from.
    fn workshop(&mut self, a: Area) {
        let k = self.k;
        let w = &self.s.world;
        self.text(Font::Text, a.x, a.y, GOLD, &say!("Erfindungen: {} von {}", w.ideas.count_ones(), ideas::COUNT));
        let y = a.y + 24.0 * k;
        let Some(most) = w.riddle() else {
            self.text(Font::Text, a.x, y, GREEN, "Alles ist erfunden.");
            return;
        };
        let choices = w.choices();
        for (i, n) in choices.iter().enumerate() {
            let idea = &IDEAS[usize::from(*n)];
            let y = y + i as f32 * 50.0 * k;
            self.button(Area::new(a.x, y, 160.0 * k, 25.0 * k), Act::Do(Command::Invent(*n)), true, idea.name);
            self.text(Font::Small, a.x, y + 28.0 * k, INK, idea.text);
        }
        if choices.is_empty() {
            self.p.bar(Area::new(a.x, y + 3.0 * k, a.w - 6.0 * k, 11.0 * k), w.sparks as f32 / most as f32, GREEN);
            let shops = w.everyone().any(|b| b.kind == Kind::Makerspace);
            let text = if shops { "Je zufriedener die Bewohner rings um einen Makerspace sind, desto schneller reift die nächste Idee." } else { "Dafür brauchst du einen Makerspace in der Nähe von Wohnhäusern." };
            self.p.block(self.l, Font::Small, [a.x, y + 22.0 * k], a.w, PALE, text);
        }
    }

    /// Mood, goods and comforts of the chosen house.
    pub(super) fn house(&mut self, x: f32, y: f32, wide: f32, line: f32, n: u16) -> f32 {
        let k = self.k;
        let w = &self.s.world;
        let Some(b) = w.building(n) else { return y };
        let mut y = y;
        let c = feeling(b.mood.into());
        self.text(Font::Text, x, y, INK, &say!("{} von {} Bewohnern", b.people, beds(b.level)));
        let bonus = w.decoration_bonus(n);
        if bonus > 0 {
            self.text(Font::Small, x + wide - 70.0 * k, y + 2.0 * k, GREEN, "Deko");
            self.text(Font::Small, x + wide - 28.0 * k, y + 2.0 * k, GREEN, &format!("+{}", bonus));
        }
        y += line;
        if b.people > 0 {
            let (status, color) = super::education::stage(w, n);
            self.text(Font::Small, x, y + k, color, &status);
            y += line;
        }
        self.p.bar(Area::new(x, y + 4.0 * k, wide - 34.0 * k, 9.0 * k), f32::from(b.mood) / 100.0, c);
        self.text(Font::Text, x + wide - 26.0 * k, y, c, &format!("{}", b.mood));
        y += line;
        let list = needs(b.level);
        for (i, (good, _)) in list.iter().enumerate() {
            let there = b.content & (1 << i) != 0;
            let (x, y) = (x + (i % 2) as f32 * wide / 2.0, y + (i / 2) as f32 * line);
            self.p.icon(good_icon(*good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), if there { 1.0 } else { 0.4 });
            self.text(Font::Text, x + 24.0 * k, y, if there { INK } else { RED }, good.name());
        }
        y += list.len().div_ceil(2) as f32 * line;
        for (i, comfort) in comforts(b.level).iter().enumerate() {
            let there = b.quarter & (1 << i) != 0;
            self.p.piece(if there { Part::Green } else { Part::Amber }, [x + 8.0 * k, y + 8.0 * k], if there { 1.0 } else { 0.6 });
            let text = match comfort.place {
                _ if there => String::from(comfort.name),
                None => w.noise(n).and_then(|m| w.building(m)).map_or(String::from("Zu laut"), |m| say!("Zu laut: {}", m.kind.spec().name)),
                Some(kind) if w.place_for(n, kind).is_some() => say!("Steht still: {}", kind.spec().name),
                Some(kind) => say!("Fehlt in der Nähe: {}", kind.spec().name),
            };
            self.text(Font::Text, x + 24.0 * k, y, if there { INK } else { GOLD }, &text);
            y += line;
        }
        if w.plea.is_some_and(|p| p.house == n && p.until > w.now) {
            self.button(Area::new(x, y, wide, 25.0 * k), Act::Open(Window::Homes), true, "Hier hat jemand einen Wunsch");
        } else if w.feasts(n) {
            self.text(Font::Text, x, y, GREEN, "Hier wird gefeiert");
        }
        y + self.house_note(n) * line
    }
    /// Rows for a wish or a feast.
    fn house_note(&self, n: u16) -> f32 {
        let w = &self.s.world;
        if w.plea.is_some_and(|p| p.house == n && p.until > w.now) { 1.3 } else if w.feasts(n) { 1.0 } else { 0.0 }
    }
    pub(super) fn house_rows(&self, n: u16) -> f32 {
        let level = self.s.world.building(n).map_or(1, |b| b.level);
        let family = self.s.world.building(n).is_some_and(|b| b.people > 0);
        2.0 + f32::from(u8::from(family)) + needs(level).len().div_ceil(2) as f32 + comforts(level).len() as f32 + self.house_note(n)
    }
}
