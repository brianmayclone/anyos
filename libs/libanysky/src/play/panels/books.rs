//! Windows to look things up: research, trade, report and help.

use super::*;

impl Draw<'_> {
    pub(super) fn research(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let labs = w.everyone().filter(|b| b.kind == Kind::Lab).count();
        let a = self.window(760.0, 424.0, "Forschung", if labs == 0 { "Dafür brauchst du ein Labor." } else { "" });
        const PAGE: usize = 12;
        let page = self.pages(a, TOPICS.len().div_ceil(PAGE));
        let status = match w.studying {
            Some((t, _, until)) => say!("{}: noch {}", TOPICS[t as usize].name, clock(until.saturating_sub(w.now))),
            None => say!("{} von {} erforscht. Bis zu 4 Labore forschen gemeinsam.", w.known.count_ones(), TOPICS.len()),
        };
        self.text(Font::Text, a.x, a.y + a.h - 22.0 * k, PALE, &status);
        let (cw, ch) = ((a.w - 20.0 * k) / 3.0, 90.0 * k);
        for (i, t) in TOPICS.iter().enumerate().skip(page * PAGE).take(PAGE) {
            let Some(id) = topic(i as u8) else { continue };
            let i = i % PAGE;
            let c = Area::new(a.x + (i % 3) as f32 * (cw + 10.0 * k), a.y + (i / 3) as f32 * (ch + 7.0 * k), cw, ch);
            let known = w.knows(id);
            let open = t.after.is_none_or(|t| w.knows(t));
            let busy = w.studying.filter(|s| s.0 == id);
            let hot = self.hot(c) && open && !known;
            self.p.button(c, hot, false);
            if known {
                self.p.fade(c.inner(4.0 * k), [0.13, 0.22, 0.13, 1.0], [0.09, 0.15, 0.09, 1.0]);
            }
            let dim = if open || known { INK } else { [0.48, 0.43, 0.36, 1.0] };
            let x = c.x + 11.0 * k;
            self.text(Font::Text, x, c.y + 7.0 * k, if known { GREEN } else if open { GOLD } else { dim }, t.name);
            self.p.block(self.l, Font::Small, [x, c.y + 26.0 * k], cw - 20.0 * k, dim, t.text);
            if let Some((_, since, until)) = busy {
                self.p.bar(Area::new(x, c.y + 68.0 * k, cw - 22.0 * k, 10.0 * k), (w.now - since) as f32 / (until - since).max(1) as f32, [0.45, 0.9, 0.5, 1.0]);
            } else if known {
                self.text(Font::Small, x, c.y + 66.0 * k, GREEN, "Erforscht");
            } else if let Some(after) = t.after.filter(|_| !open) {
                self.text(Font::Small, x, c.y + 66.0 * k, dim, &say!("Nach: {}", TOPICS[after as usize].name));
            } else {
                self.cost(x, c.y + 64.0 * k, t.crowns, t.goods, false);
            }
            self.spots.push((c, if open && !known { Act::Do(Command::Study(id)) } else { Act::Nothing }));
        }
    }

    pub(super) fn trade(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(620.0, 424.0, "Handel", "");
        let hint = if w.site == Site::Orbit { "Kein Händler fliegt so hoch. Die Raketenfähre bringt, was hier fehlt." } else if w.count(Kind::Dock) == 0 { "Ohne Lufthafen kommt niemand." } else { "Alle 3 Minuten legt ein Luftschiff an und nimmt oder bringt bis zu 40 Stück je Ware." };
        self.text(Font::Small, a.x, a.y - 2.0 * k, if w.count(Kind::Dock) == 0 { RED } else { PALE }, hint);
        const PAGE: usize = 13;
        let page = self.pages(a, (goods::COUNT - 1).div_ceil(PAGE));
        let row = 28.0 * k;
        for (i, good) in goods::ALL.into_iter().filter(|g| *g != Good::Spoil).skip(page * PAGE).take(PAGE).enumerate() {
            let y = a.y + 20.0 * k + i as f32 * row;
            let o = w.orders[good as usize];
            self.p.icon(good_icon(good), Area::new(a.x, y, 22.0 * k, 22.0 * k), 1.0);
            self.text(Font::Text, a.x + 30.0 * k, y + 2.0 * k, INK, good.name());
            self.text(Font::Text, a.x + 134.0 * k, y + 2.0 * k, PALE, &format!("{}", w.stock[good as usize]));
            let (name, next) = match o.deal { Deal::None => ("–", Deal::Sell), Deal::Sell => ("Verkaufen über", Deal::Buy), Deal::Buy => ("Kaufen bis", Deal::None) };
            let order = |deal, level| Act::Do(Command::Trade { good, order: Order { deal, level } });
            self.button(Area::new(a.x + 186.0 * k, y, 128.0 * k, 24.0 * k), order(next, o.level), o.deal != Deal::None, name);
            if o.deal != Deal::None {
                self.button(Area::new(a.x + 324.0 * k, y, 28.0 * k, 24.0 * k), order(o.deal, o.level.saturating_sub(10)), false, "–");
                self.centered(Font::Text, Area::new(a.x + 352.0 * k, y, 48.0 * k, 24.0 * k), INK, &format!("{}", o.level));
                self.button(Area::new(a.x + 400.0 * k, y, 28.0 * k, 24.0 * k), order(o.deal, (o.level + 10).min(2000)), false, "+");
            }
            let price = match o.deal { Deal::Buy => say!("{} Kronen", asks(good)), _ => say!("{} Kronen", good.price()) };
            self.text(Font::Text, a.x + 446.0 * k, y + 2.0 * k, GOLD, &price);
        }
    }

    /// The story so far: titles at the left, the page at the right.
    pub(super) fn log(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let a = self.window(700.0, 330.0, "Logbuch", "");
        let list: Vec<usize> = (0..story::PAGES.len()).filter(|n| (story::PAGES[*n].open)(w)).collect();
        for (i, n) in list.iter().enumerate() {
            let c = Area::new(a.x, a.y + i as f32 * 27.0 * k, 218.0 * k, 25.0 * k);
            self.button(c, Act::Entry(*n), self.s.entry == *n, story::PAGES[*n].title);
        }
        let entry = self.s.entry.min(story::PAGES.len() - 1);
        let x = a.x + 240.0 * k;
        let wide = a.w - 246.0 * k;
        self.text(Font::Title, x, a.y + 4.0 * k, GOLD, story::PAGES[entry].title);
        let mut y = a.y + 36.0 * k;
        y += self.p.block(self.l, Font::Text, [x, y], wide, INK, story::text(w, entry)) + 20.0 * k;
        if w.ending > 0 && entry + 1 == story::PAGES.len() {
            self.p.block(self.l, Font::Small, [x, y], wide, PALE, "Die Geschichte ist erzählt. Die Inseln laufen weiter, solange du willst.");
        } else if entry == *list.last().unwrap_or(&0) {
            self.p.block(self.l, Font::Small, [x, y], wide, PALE, "Die nächste Seite schreibt sich, wenn die Inseln weiter wachsen.");
        }
    }

    pub(super) fn report(&mut self) {
        let k = self.k;
        let Some(r) = &self.s.report else { return };
        let list: Vec<(Good, u64)> = goods::ALL.into_iter().map(|g| (g, r.made[g as usize])).filter(|t| t.1 > 0).collect();
        let rows = list.len().div_ceil(2) as f32;
        let a = self.window(490.0, 96.0 + rows * 26.0, "Während du weg warst", "");
        self.text(Font::Text, a.x, a.y, INK, &say!("Die Fabrik lief {} ohne dich.", clock(r.away)));
        self.text(Font::Text, a.x, a.y + 24.0 * k, GOLD, &say!("Eingenommen: {} Kronen", number(r.earned)));
        for (i, (good, n)) in list.iter().enumerate() {
            let (x, y) = (a.x + (i % 2) as f32 * 215.0 * k, a.y + 56.0 * k + (i / 2) as f32 * 26.0 * k);
            self.p.icon(good_icon(*good), Area::new(x, y, 22.0 * k, 22.0 * k), 1.0);
            self.text(Font::Text, x + 30.0 * k, y + 2.0 * k, INK, good.name());
            self.text(Font::Text, x + 140.0 * k, y + 2.0 * k, GREEN, &say!("+{}", number(*n as i64)));
        }
        self.button(Area::new(a.x + a.w / 2.0 - 60.0 * k, a.y + a.h - 28.0 * k, 120.0 * k, 28.0 * k), Act::Close, true, "Weiter");
    }

    pub(super) fn help(&mut self) {
        let k = self.k;
        const KEYS: [(&str, &str); 15] = [
            ("Linke Taste", "wählen, bauen, Wege und Leitungen ziehen, Insel schieben"),
            ("Rechte Taste", "ziehen dreht den Blick, klicken legt das Werkzeug weg"),
            ("Mausrad", "näher und weiter"),
            ("W A S D, Pfeile", "über die Insel fahren"),
            ("Q und E", "Blick drehen"),
            ("R", "Gebäude drehen"),
            ("Tab", "Signalansicht: Grün läuft, Bernstein wartet, Rot steht"),
            ("X", "abreißen"),
            ("F, H, G, K", "Forschung, Handel, alle Gebäude, Karte der Inseln"),
            ("Z", "Bewohner, ihre Wünsche und Erfindungen"),
            ("L und B", "LOTSE und das Logbuch"),
            ("C", "Lochkarten und alte Erinnerungen"),
            ("1 bis 8", "Gruppen der Werkzeuge"),
            ("Leertaste", "Zeit anhalten"),
            ("Escape", "zurück, zuletzt ins Menü"),
        ];
        let a = self.window(620.0, 376.0, "Bedienung", "");
        for (i, (key, text)) in KEYS.iter().enumerate() {
            let y = a.y + i as f32 * 25.0 * k;
            self.text(Font::Text, a.x, y, GOLD, key);
            self.text(Font::Text, a.x + 136.0 * k, y, INK, text);
        }
    }
}
