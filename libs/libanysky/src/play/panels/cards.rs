//! Punched cards: the card on the bench, the stack of the isle beside it, and
//! the memories that LOTSE left on others.

use super::*;
use crate::rules::cards::{Card, Sign, What, LARGE, MOST, READERS, SMALL};
use crate::rules::memory::{self, MEMORIES};

/// Everything a condition can be about.
const WHATS: usize = goods::COUNT + 3;

fn what(n: usize) -> What {
    match n % WHATS {
        n if n < goods::COUNT => What::Good(goods::ALL[n]),
        n if n == goods::COUNT => What::Storm,
        n if n == goods::COUNT + 1 => What::Night,
        _ => What::Warning,
    }
}
fn number_of(w: What) -> usize {
    match w { What::Good(g) => g as usize, What::Storm => goods::COUNT, What::Night => goods::COUNT + 1, What::Warning => goods::COUNT + 2 }
}
fn name(s: Sign) -> &'static str {
    match (s.what, s.above) {
        (What::Good(good), _) => good.name(),
        (What::Storm, true) => "Sturm naht",
        (What::Storm, false) => "kein Sturm",
        (What::Warning, true) => "Inselwarnung",
        (What::Warning, false) => "keine Warnung",
        (What::Night, true) => "Nacht",
        (What::Night, false) => "Tag",
    }
}
/// A condition as it is punched, with the word before it.
fn words(first: &str, s: Sign) -> String {
    match s.what {
        What::Good(_) if s.above => say!("{} {} über {}", first, name(s), s.level & !crate::rules::cards::SHUTTER),
        What::Good(_) => say!("{} {} unter {}", first, name(s), s.level & !crate::rules::cards::SHUTTER),
        _ => say!("{} {}", first, name(s)),
    }
}
fn deed(c: &Card) -> String {
    if c.shutter() {
        return String::from(if c.on { "dann Beobachtung frei" } else { "dann Beobachtung sperren" });
    }
    say!("dann {} {}", c.kind.spec().name, if c.on { "an" } else { "aus" })
}

impl Draw<'_> {
    fn card_tabs(&mut self, a: Area) {
        self.tabs(a, &[("80 Spalten", Window::Cards(LARGE as u8)), ("96 Spalten", Window::Cards(SMALL as u8)), ("Erinnerungen", Window::Memories)]);
    }

    /// The controls for one condition.
    fn sign(&mut self, x: f32, y: f32, s: Sign, act: impl Fn(Sign) -> Act) {
        let k = self.k;
        let high = 26.0 * k;
        let step = |by: usize| act(Sign { what: what(number_of(s.what) + by), ..s });
        let shown = if let What::Good(good) = s.what { good.name() } else { name(Sign { above: true, ..s }) };
        let mut x = self.stepper(Area::new(x, y, 176.0 * k, high), step(WHATS - 1), step(1), shown);
        let good = matches!(s.what, What::Good(_));
        let side = match (good, s.above) { (true, true) => "über", (true, false) => "unter", (_, true) => "ja", _ => "nein" };
        self.button(Area::new(x, y, 60.0 * k, high), act(Sign { above: !s.above, ..s }), false, side);
        x += 64.0 * k;
        if good {
            let level = |d: i16| act(Sign { level: (s.level & !crate::rules::cards::SHUTTER).saturating_add_signed(d).min(2000) | (s.level & crate::rules::cards::SHUTTER), ..s });
            self.stepper(Area::new(x, y, 104.0 * k, high), level(-10), level(10), &format!("{}", s.level & !crate::rules::cards::SHUTTER));
        }
    }

    pub(super) fn cards(&mut self, deck: u8) {
        let k = self.k;
        let w = &self.s.world;
        let d = usize::from(deck);
        let a = self.window(724.0, 424.0, "Lochkarten", "");
        self.card_tabs(a);
        let c = self.s.card;
        let top = a.y + 34.0 * k;
        // The card on the bench.
        let wide = if d == LARGE { 452.0 } else { 262.0 } * k;
        let then = deed(&c);
        if d == LARGE {
            let text = format!("{} {}", words("Wenn", c.when), then);
            self.p.large_card(self.l, Area::new(a.x, top, wide, 199.0 * k), &text);
        } else {
            let (when, and) = (words("Wenn", c.when), c.and.map_or(String::new(), |s| words("und", s)));
            self.p.small_card(self.l, Area::new(a.x + 95.0 * k, top, wide, 212.0 * k), [&when, &and, &then]);
        }
        self.deck(Area::new(a.x + 466.0 * k, top, a.w - 466.0 * k, 218.0 * k), d);

        let mut y = a.y + 262.0 * k;
        let left = a.x + 54.0 * k;
        self.text(Font::Text, a.x, y + 4.0 * k, GOLD, "Wenn");
        self.sign(left, y, c.when, |s| Act::Draft(Card { when: s, ..c }));
        y += 32.0 * k;
        if d == SMALL {
            self.text(Font::Text, a.x, y + 4.0 * k, GOLD, "Und");
            match c.and {
                Some(s) => {
                    self.sign(left, y, s, |s| Act::Draft(Card { and: Some(s), ..c }));
                    self.button(Area::new(left + 354.0 * k, y, 26.0 * k, 26.0 * k), Act::Draft(Card { and: None, ..c }), false, "×");
                }
                None => {
                    let more = Sign { what: What::Storm, above: false, level: 50 };
                    self.button(Area::new(left, y, 220.0 * k, 26.0 * k), Act::Draft(Card { and: Some(more), ..c }), false, "Zweite Bedingung");
                }
            }
            y += 32.0 * k;
        }
        self.text(Font::Text, a.x, y + 4.0 * k, GOLD, "Dann");
        let mut kinds: Vec<_> = kinds::ALL.into_iter().filter(|m| m.carded() && (*m == c.kind || m.spec().needs.is_none_or(|t| w.knows(t))))
            .map(|m| (m, false)).collect();
        if let Some(i) = kinds.iter().position(|m| m.0 == Kind::Observatory) {
            kinds.insert(i+1, (Kind::Observatory, true));
        }
        let at = kinds.iter().position(|m| *m == (c.kind,c.shutter())).unwrap_or(0);
        let kind = |by: usize| {
            let (target, shutter) = kinds[(at+by)%kinds.len()];
            Act::Draft(c.target(target,shutter))
        };
        let title = if c.shutter() { "Beobachtungsplan" } else { c.kind.spec().name };
        let x = self.stepper(Area::new(left, y, 240.0 * k, 26.0 * k), kind(kinds.len() - 1), kind(1), title);
        self.button(Area::new(x, y, 60.0 * k, 26.0 * k), Act::Draft(Card { on: !c.on, ..c }), c.on, if c.on { "an" } else { "aus" });

        let cards = w.decks[d].cards.len();
        let picked = self.s.picked.filter(|n| usize::from(*n) < cards);
        let why = w.can_punch(d).and(if picked.is_none() && cards >= MOST[d] { Err(Refused::DeckFull) } else { Ok(()) });
        let x = a.x + 466.0 * k;
        self.deed(Area::new(x, a.y + 262.0 * k, a.w - 466.0 * k, 30.0 * k), Act::Stamp, why, if picked.is_some() { "Karte ersetzen" } else { "Karte stanzen" });
        let note = match why { Err(why) => (RED, why.text()), Ok(()) => (PALE, "Die Löcher sind der echte Code.") };
        self.p.block(self.l, Font::Small, [x, a.y + 300.0 * k], a.w - 466.0 * k, note.0, note.1);

        // What the reader does with them.
        let y = a.y + a.h - 58.0 * k;
        let speed = w.reading(d);
        let round = w.decks[d].round(d);
        if cards == 0 {
            self.text(Font::Text, a.x, y, PALE, "Der Stapel ist leer.");
        } else if speed == 0 {
            self.text(Font::Text, a.x, y, RED, &say!("Der Stapel steht: Hier läuft kein {}.", READERS[d].spec().name));
        } else {
            let seconds = (round * 1000 / speed).div_ceil(5000) * 5;
            self.text(Font::Text, a.x, y, GREEN, &say!("Der Leser braucht {} s für den ganzen Stapel.", seconds));
            self.p.bar(Area::new(a.x + 466.0 * k, y + 5.0 * k, a.w - 466.0 * k, 9.0 * k), w.decks[d].spent as f32 / round as f32, GREEN);
        }
        self.p.block(self.l, Font::Small, [a.x, y + 22.0 * k], a.w, PALE, "Für jedes Gebäude gilt die letzte Karte, die zutrifft. Trifft keine zu, gilt das Gegenteil der ersten. Karten gehen vor LOTSE, kleine Karten vor großen.");
    }

    /// The cards that are punched, one row each.
    fn deck(&mut self, a: Area, d: usize) {
        let k = self.k;
        let w = &self.s.world;
        let cards = &w.decks[d].cards;
        let row = a.h / MOST[d] as f32;
        let high = row - 2.0 * k;
        for n in 0..MOST[d] {
            let r = Area::new(a.x, a.y + n as f32 * row, a.w, high);
            let Some(c) = cards.get(n) else {
                self.p.fill(r, [0.0, 0.0, 0.0, 0.16]);
                continue;
            };
            let id = n as u8;
            let body = Area::new(r.x, r.y, r.w - 52.0 * k, high);
            let on = self.s.picked == Some(id);
            let paper = if on { [0.93, 0.80, 0.50, 1.0] } else if self.hot(body) { [0.80, 0.70, 0.50, 1.0] } else { [0.68, 0.59, 0.42, 1.0] };
            self.p.fill(body, paper);
            self.spots.push((body, Act::PickCard(id)));
            let dark = [0.16, 0.10, 0.05, 1.0];
            let icon = high.min(20.0 * k);
            let ty = r.y + (high - self.high(Font::Small)) / 2.0;
            let mut x = body.x + 5.0 * k;
            for s in core::iter::once(c.when).chain(c.and) {
                match s.what {
                    What::Good(good) => {
                        self.p.icon(good_icon(good), Area::new(x, r.y + (high - icon) / 2.0, icon, icon), 1.0);
                        x += icon + 1.0 * k;
                        x += self.text(Font::Small, x, ty, dark, &format!("{}{}", if s.above { ">" } else { "<" }, s.level & !crate::rules::cards::SHUTTER)) + 5.0 * k;
                    }
                    _ => x += self.text(Font::Small, x, ty, dark, match (s.what, s.above) { (What::Storm, true) => "Sturm", (What::Storm, false) => "ruhig", (What::Warning, true) => "Alarm", (What::Warning, false) => "klar", (_, true) => "Nacht", _ => "Tag" }) + 5.0 * k,
                }
            }
            let x = body.x + body.w - icon - 28.0 * k;
            self.p.icon(kind_icon(c.kind), Area::new(x, r.y + (high - icon) / 2.0, icon, icon), 1.0);
            self.text(Font::Small, x + icon + 4.0 * k, ty, if c.on { [0.05, 0.32, 0.08, 1.0] } else { [0.50, 0.08, 0.03, 1.0] }, if c.on { "an" } else { "aus" });
            if self.hot(body) {
                let text = format!("{} {} {}", words("Wenn", c.when), c.and.map_or(String::new(), |s| words("und", s)), deed(c));
                let wide = self.l.width(Font::Text, &text) + 28.0 * k;
                self.late = Some(((a.x + a.w - wide).max(4.0 * k), r.y - 32.0 * k, text));
            }
            let x = body.x + body.w + 3.0 * k;
            self.button(Area::new(x, r.y, 23.0 * k, high), if n > 0 { Act::RaiseCard(id) } else { Act::Nothing }, false, if n > 0 { "«" } else { "·" });
            self.button(Area::new(x + 25.0 * k, r.y, 23.0 * k, high), Act::DropCard(id), false, "×");
        }
    }

    pub(super) fn memories(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(724.0, 424.0, "Lochkarten", "");
        self.card_tabs(a);
        let n = self.s.stack.min(memory::COUNT - 1);
        for (i, m) in MEMORIES.iter().enumerate() {
            let r = Area::new(a.x, a.y + (38.0 + i as f32 * 48.0) * k, 150.0 * k, 28.0 * k);
            let found = w.stack_found(i);
            self.button(r, Act::Stack(i), i == n, if found { m.title } else { "?" });
            let (color, text) = if w.remembers(i) { (GREEN, "Gelesen") } else { (PALE, m.site.place().name) };
            self.text(Font::Small, r.x + 6.0 * k, r.y + 29.0 * k, color, text);
        }
        let m = &MEMORIES[n];
        let (x, wide) = (a.x + 166.0 * k, a.w - 166.0 * k);
        if !w.stack_found(n) {
            self.p.block(self.l, Font::Text, [x, a.y + 44.0 * k], wide, INK, "Dieser Stapel liegt noch auf einer Insel, auf der niemand wohnt.");
            return;
        }
        let known = w.remembers(n);
        self.text(Font::Title, x, a.y + 34.0 * k, GOLD, m.title);
        let hint = if known { "LOTSE hat daraus gelernt." } else { "Jemand hat den Stapel fallen lassen. Ordne ihn: Text, Nummer und Bleistiftstrich helfen." };
        self.text(Font::Small, x, a.y + 58.0 * k, PALE, hint);
        let row = 48.0 * k;
        for (i, at) in (0..memory::CARDS).enumerate() {
            let card = if known { i as u8 } else { self.s.order[at] };
            let (number, line) = memory::legible(w.seed, n, card);
            let c = Area::new(x, a.y + 80.0 * k + i as f32 * row, wide - 40.0 * k, row - 5.0 * k);
            let mark = (line || known).then_some(f32::from(card) / (memory::CARDS - 1) as f32);
            self.p.old_card(self.l, c, m.lines[usize::from(card)], (number || known).then_some(card), mark);
            if !known && i > 0 {
                // Between the two that change places.
                self.button(Area::new(c.x + c.w + 8.0 * k, c.y - 17.0 * k, 30.0 * k, 30.0 * k), Act::SwapOld(i), false, "×");
            }
        }
        let y = a.y + 88.0 * k + memory::CARDS as f32 * row;
        if known {
            self.p.block(self.l, Font::Text, [x, y], wide, INK, m.after);
        } else {
            let read = Act::Do(Command::Recall { stack: n as u8, order: self.s.order });
            self.deed(Area::new(x, y, 240.0 * k, 30.0 * k), read, w.can_recall(), "Stapel einlesen");
            self.text(Font::Small, x + 252.0 * k, y + 8.0 * k, PALE, "× tauscht zwei Nachbarn.");
        }
    }
}
