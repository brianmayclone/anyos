//! The plate of the building that is chosen.

use super::*;

impl Draw<'_> {
    pub(super) fn chosen(&mut self) {
        let k = self.k;
        let w = &self.s.world;
        let Some((n, b)) = self.s.chosen.and_then(|n| Some((n, w.building(n)?))) else { return };
        let spec = b.kind.spec();
        let wide = 280.0 * k;
        let line = self.high(Font::Text) + 7.0 * k;
        let house = b.kind == Kind::House;
        let trouble = goals::trouble(w, n);
        let rows = 1.0
            + spec.recipe.as_ref().map_or(0.0, |r| (r.takes.len() + r.gives.len()) as f32 + 1.0)
            + if house { needs(b.level).len() as f32 + 1.0 } else { 0.0 }
            + f32::from(u8::from(b.kind == Kind::Depot))
            + if b.kind == Kind::Station { 7.0 } else { 0.0 }
            + f32::from(u8::from(spec.steam > 0 || spec.power > 0))
            + if b.kind == Kind::Boiler { 3.0 } else { 0.0 };
        let better = if house { upgrade(b.level) } else { None };
        let h = self.high(Font::Title) + rows * line + 72.0 * k + if better.is_some() { line * 2.0 } else { 0.0 };
        let a = Area::new(self.width() - wide - 8.0 * k, if self.narrow() { 120.0 } else { 92.0 } * k, wide, h);
        self.plate(a);
        let x = a.x + 20.0 * k;
        let mut y = a.y + 14.0 * k;
        self.p.piece(Part::Dial, [a.x + a.w - 34.0 * k, a.y + 34.0 * k], 1.0);
        let speed = if b.kind == Kind::Boiler { boiler_load(w, n) as f32 / BOILER as f32 } else if !b.on { 0.0 } else if b.runs() { if spec.recipe.is_some() { f32::from(b.rate) / 1000.0 } else { 1.0 } } else { 0.0 };
        self.p.needle([a.x + a.w - 34.0 * k, a.y + 34.0 * k], 20.0 * k, speed, false);
        self.text(Font::Title, x, y, GOLD, &if house { format!("Haus: {}", LEVELS[usize::from(b.level.clamp(1, 4)) - 1]) } else { String::from(spec.name) });
        y += self.high(Font::Title) + 4.0 * k;
        match trouble {
            Some((text, good)) => {
                let t = good.map_or(String::from(text), |g| format!("{text} {}", g.name()));
                self.text(Font::Text, x, y, if b.on { RED } else { PALE }, &t);
            }
            None => { self.text(Font::Text, x, y, GREEN, if house { "Zufrieden" } else { "Läuft" }); }
        }
        y += line;
        if let Some(r) = &spec.recipe {
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), b.progress(w.now), [0.92, 0.64, 0.24, 1.0]);
            y += line;
            let rows = r.takes.iter().zip(b.has).map(|(t, n)| (t.0, n, wants(b.kind, t.0))).chain(r.gives.iter().zip(b.done).map(|(t, n)| (t.0, n, holds(b.kind, t.0))));
            for (good, n, most) in rows.collect::<Vec<_>>() {
                self.p.icon(good_icon(good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), 1.0);
                self.text(Font::Text, x + 26.0 * k, y, INK, good.name());
                self.text(Font::Text, x + 180.0 * k, y, PALE, &format!("{n} / {most}"));
                y += line;
            }
        }
        if spec.steam > 0 || spec.power > 0 {
            let power = spec.power > 0;
            let (need, name) = if power { (spec.power, "Strom") } else { (spec.steam, "Dampf") };
            let share = w.net_of(n, power).map_or(0, |t| t.share) / 10;
            self.text(Font::Text, x, y, INK, &format!("{name}: {need} kW, bekommt {share} %"));
            y += line;
        }
        if b.kind == Kind::Boiler {
            let load = boiler_load(w, n);
            let (demand, supply) = w.net_of(n, false).map_or((0, 0), |t| (t.demand, t.supply));
            let short = demand > supply;
            self.text(Font::Text, x, y, INK, &format!("Abgerufen: {load} von {BOILER} kW"));
            y += line;
            self.p.bar(Area::new(x, y + 3.0 * k, wide - 40.0 * k, 9.0 * k), load as f32 / BOILER as f32, if short { RED } else { GREEN });
            y += line;
            self.text(Font::Text, x, y, if short { RED } else { PALE }, &format!("Bedarf im Netz: {demand} von {supply} kW"));
            y += line;
        }
        if b.kind == Kind::Depot {
            let busy = b.carts.iter().filter(|c| c.trip != crate::rules::carts::Trip::Idle).count();
            self.text(Font::Text, x, y, INK, &format!("{busy} von {} Karren unterwegs", b.carts.len()));
            y += line;
        }
        if b.kind == Kind::Station {
            self.station(x, y, wide - 40.0 * k, line, n);
        }
        if house {
            self.text(Font::Text, x, y, INK, &format!("{} von {} Bewohnern", b.people, beds(b.level)));
            y += line;
            for (i, (good, _)) in needs(b.level).iter().enumerate() {
                let there = b.content & (1 << i) != 0;
                self.p.icon(good_icon(*good), Area::new(x, y - 2.0 * k, 20.0 * k, 20.0 * k), if there { 1.0 } else { 0.4 });
                self.text(Font::Text, x + 26.0 * k, y, if there { INK } else { RED }, good.name());
                y += line;
            }
        }
        if let Some((crowns, goods, _)) = better {
            self.cost(x, y, crowns, &goods, false);
            y += line;
            if let Err(why) = w.can_upgrade(n) {
                self.text(Font::Small, x, y, PALE, why.text());
            }
        }
        let by = a.y + a.h - 42.0 * k;
        let half = (wide - 46.0 * k) / 2.0;
        if better.is_some() {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Upgrade, w.can_upgrade(n).is_ok(), "Aufwerten");
        } else if spec.workers > 0 {
            self.button(Area::new(x, by, half, 26.0 * k), Act::Switch, false, if b.on { "Anhalten" } else { "Anschalten" });
        }
        if b.kind != Kind::Heart {
            self.button(Area::new(x + half + 6.0 * k, by, half, 26.0 * k), Act::Remove, false, "Abreißen");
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
            self.text(Font::Text, x, y, GOLD, &format!("{name} {what}"));
            y += line;
            self.text(Font::Text, x, y, INK, &format!("Ladung: {} von {}", t.count(), Train::space(t.large)));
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
            self.button(Area::new(x, y, wide, 24.0 * k), Act::Train(large), why.is_none(), &format!("{name}, {} Waren", Train::space(large)));
            y += line + 6.0 * k;
            match why {
                Some(why) => { self.p.block(self.l, Font::Small, [x, y], wide, PALE, why.text()); }
                None => self.cost(x, y, crowns, list, false),
            }
            y += line;
        }
    }
}

/// Kilowatts this boiler gives at the moment. All burning boilers of a net
/// carry the same part of the load, with what the pipes lose.
fn boiler_load(w: &World, n: u16) -> i32 {
    let burns = w.building(n).is_some_and(|b| b.work.is_some());
    w.net_of(n, false).filter(|_| burns).map_or(0, |t| {
        // What comes out of the stores is part of the supply, what goes into them of the load.
        let made = t.supply + t.flow.min(0);
        if made > 0 { BOILER * (t.demand + t.flow).clamp(0, made) / made } else { 0 }
    })
}
