//! How the people of this isle are: how content, what they miss, what they
//! wish for and what they have invented.

use super::*;
use crate::rules::ideas::{self, IDEAS};
use crate::rules::mood::{comforts, FINE, LIFT};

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
        let a = self.window(700.0, 330.0, "Bewohner", "");
        let half = (a.w - 24.0 * k) / 2.0;
        let line = 24.0 * k;
        let houses = w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).count();

        self.text(Font::Text, a.x, a.y, GOLD, &format!("Zufriedenheit: {}", w.site.place().name));
        let mut y = a.y + line;
        for (name, (people, mood)) in LEVELS.iter().zip(w.moods()).filter(|l| l.1 .0 > 0) {
            self.text(Font::Text, a.x, y, INK, &format!("{people} {name}"));
            self.p.bar(Area::new(a.x + 150.0 * k, y + 4.0 * k, half - 196.0 * k, 10.0 * k), mood as f32 / 100.0, feeling(mood));
            self.text(Font::Text, a.x + half - 36.0 * k, y, feeling(mood), &format!("{mood}"));
            y += line;
        }
        if houses == 0 {
            self.text(Font::Text, a.x, y, PALE, "Hier wohnt noch niemand.");
        }

        let mut y = a.y + 5.6 * line;
        self.text(Font::Text, a.x, y, GOLD, "Was am meisten fehlt");
        y += line;
        let missing = self.missing();
        for (count, name) in missing.iter().take(6) {
            self.text(Font::Text, a.x, y, INK, name);
            self.text(Font::Text, a.x + 150.0 * k, y, PALE, &format!("in {count} von {houses} Häusern"));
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
    fn missing(&self) -> Vec<(usize, &'static str)> {
        let w = &self.s.world;
        let mut list: Vec<(usize, &'static str)> = Vec::new();
        let mut add = |name: &'static str| match list.iter_mut().find(|l| l.1 == name) {
            Some(l) => l.0 += 1,
            None => list.push((1, name)),
        };
        for (_, b) in w.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0) {
            needs(b.level).iter().enumerate().filter(|(i, _)| b.content & (1 << i) == 0).for_each(|(_, n)| add(n.0.name()));
            comforts(b.level).iter().enumerate().filter(|(i, _)| b.quarter & (1 << i) == 0).for_each(|(_, c)| add(c.name));
        }
        list.sort_by(|a, b| b.0.cmp(&a.0));
        list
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
            self.text(Font::Small, a.x, next + 23.0 * k, PALE, &format!("Noch {}. Ein Fest macht alle Häuser ringsum zufriedener.", clock(p.until - w.now)));
            let why = if w.stock[wish.good as usize] >= i32::from(wish.count) { Ok(()) } else { Err(Refused::Missing(wish.good)) };
            let by = next + 44.0 * k;
            self.deed(Area::new(a.x, by, 130.0 * k, 26.0 * k), Act::Do(Command::Grant), why, "Erfüllen");
            self.button(Area::new(a.x + 136.0 * k, by, 110.0 * k, 26.0 * k), Act::GoTo(p.house), false, "Zum Haus");
        } else if let Some(f) = w.feast.filter(|f| f.until > w.now) {
            self.text(Font::Text, a.x, y, GREEN, &format!("Es wird gefeiert, noch {}.", clock(f.until - w.now)));
            self.button(Area::new(a.x, y + 28.0 * k, 110.0 * k, 26.0 * k), Act::GoTo(f.house), false, "Zum Fest");
        } else {
            self.p.block(self.l, Font::Small, [a.x, y], a.w, PALE, "Gerade wünscht sich niemand etwas Besonderes.");
        }
    }

    /// The bar of the makerspaces, or the ideas to choose from.
    fn workshop(&mut self, a: Area) {
        let k = self.k;
        let w = &self.s.world;
        self.text(Font::Text, a.x, a.y, GOLD, &format!("Erfindungen: {} von {}", w.ideas.count_ones(), ideas::COUNT));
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
        self.text(Font::Text, x, y, INK, &format!("{} von {} Bewohnern", b.people, beds(b.level)));
        let bonus = w.decoration_bonus(n);
        if bonus > 0 {
            self.text(Font::Small, x + wide - 70.0 * k, y + 2.0 * k, GREEN, "Deko");
            self.text(Font::Small, x + wide - 28.0 * k, y + 2.0 * k, GREEN, &format!("+{}", bonus));
        }
        y += line;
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
                None => w.noise(n).and_then(|m| w.building(m)).map_or(String::from("Zu laut"), |m| format!("Zu laut: {}", m.kind.spec().name)),
                Some(kind) if w.place_for(n, kind).is_some() => format!("Steht still: {}", kind.spec().name),
                Some(kind) => format!("Fehlt in der Nähe: {}", kind.spec().name),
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
        2.0 + needs(level).len().div_ceil(2) as f32 + comforts(level).len() as f32 + self.house_note(n)
    }
}
