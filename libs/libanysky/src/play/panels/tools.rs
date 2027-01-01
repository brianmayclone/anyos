//! The tools below and what each one is good for.

use super::*;
use crate::play::act::WORKSHOP;

impl Draw<'_> {
    pub(super) fn tools(&mut self) {
        let k = self.k;
        let (size, gap) = (52.0 * k, 5.0 * k);
        let tab = 26.0 * k;
        let bottom = self.p.size[1] - 8.0 * k;
        let tabs = 95.0 * k * GROUPS.len() as f32;
        let x0 = (self.width() - tabs) / 2.0;
        let foot = Area::new(x0 - 12.0 * k, bottom - tab - 9.0 * k, tabs + 20.0 * k, tab + 18.0 * k);
        self.p.iron(foot.inner(3.0 * k));
        self.p.frame(foot, false);
        self.spots.push((foot, Act::Nothing));
        for (i, g) in GROUPS.iter().enumerate() {
            let a = Area::new(x0 + i as f32 * 95.0 * k, bottom - tab, 92.0 * k, tab);
            self.button(a, Act::Group(i), self.s.group == Some(i), g.name);
        }
        let Some(g) = self.s.group.and_then(|n| GROUPS.get(n)) else { return };
        let workshop = self.s.group == Some(WORKSHOP);
        let extra = if workshop { 148.0 * k } else { 0.0 };
        let count = g.tools.len() as f32;
        let size = size.min((self.width() - extra - 24.0 * k + gap) / count - gap);
        let wide = (size + gap) * count - gap + extra;
        let a = Area::new((self.width() - wide) / 2.0 - 10.0 * k, bottom - tab - size - 33.0 * k, wide + 20.0 * k, size + 18.0 * k);
        self.p.iron(a.inner(3.0 * k));
        self.p.frame(a, false);
        self.spots.push((a, Act::Nothing));
        let mut about = None;
        for (i, tool) in g.tools.iter().enumerate() {
            let c = Area::new(a.x + 10.0 * k + i as f32 * (size + gap), a.y + 9.0 * k, size, size);
            let hot = self.hot(c);
            let open = tool.closed(&self.s.world).is_none();
            self.p.slot(c, hot, self.s.tool == Some(*tool));
            self.p.icon(tool.icon(), c.inner(6.0 * k), if open { 1.0 } else { 0.28 });
            self.spots.push((c, Act::Pick(*tool)));
            if hot {
                about = Some(*tool);
            }
        }
        if workshop {
            let x = a.x + a.w - extra;
            self.button(Area::new(x, a.y + 7.0 * k, 138.0 * k, 26.0 * k), Act::Open(Window::Bench), false, "Tüftelbank");
            self.button(Area::new(x, a.y + 36.0 * k, 138.0 * k, 26.0 * k), Act::Open(Window::Plans), false, &say!("Baupläne  {} / {}", self.s.world.plans.len(), crate::rules::bench::LIMIT));
        }
        if let Some(tool) = about.or(self.s.tool) {
            self.about(tool, a.y - 8.0 * k);
        }
    }

    /// What a tool is good for, above the tools.
    pub(super) fn about(&mut self, tool: Tool, bottom: f32) {
        let k = self.k;
        let wide = 450.0 * k;
        let spec = if let Tool::Build(kind) | Tool::Plan(_, kind) = tool { Some((kind, kind.spec())) } else { None };
        let plan = if let Tool::Plan(i, _) = tool { self.s.world.plans.get(i as usize) } else { None };
        let (title, line) = (self.high(Font::Title), self.high(Font::Text) + 6.0 * k);
        let mut probe = Plates::new(self.p.size, k);
        let words = probe.block(self.l, Font::Text, [0.0; 2], wide - 40.0 * k, INK, tool.text());
        let locked = tool.closed(&self.s.world).map(|c| match c {
            Closed::Electricians(v) => String::from(Refused::Electricians(v).text()),
            Closed::Unknown(t) => say!("Erst erforschen: {}", TOPICS[t as usize].name),
            Closed::Only(site) => say!("Nur auf der Insel: {}", site.place().name),
            Closed::NoAir => String::from("Hier oben gibt es keine Luft"),
        });
        let rows = spec.map_or(0.0, |(_, s)| 2.0 + f32::from(u8::from(s.recipe.is_some()))) + f32::from(u8::from(locked.is_some()));
        let sketch = self.s.sketch().filter(|_| tool.draws() && self.s.tool == Some(tool));
        let rows = rows + sketch.as_ref().map_or(0.0, |s| s.words.len() as f32 + f32::from(u8::from(s.price.is_some())) + f32::from(u8::from(s.why.is_some())));
        let h = title + words + rows * line + 32.0 * k + if plan.is_some() { line } else { 0.0 };
        let a = Area::new((self.width() - wide) / 2.0, bottom - h, wide, h);
        self.plate(a);
        let x = a.x + 20.0 * k;
        let mut y = a.y + 13.0 * k;
        if let Some(plan) = plan {
            let font = if self.l.wide(Font::Title, &plan.name) > wide - 40.0 * k { Font::Text } else { Font::Title };
            self.p.typed(self.l, font, [x, y], GOLD, &plan.name);
            y += line;
            self.text(Font::Text, x, y, GREEN, &say!("{} · Tempo: {} % · Lärm: {} Felder", tool.name(), plan.design.speed(), plan.design.noise()));
        } else {
            self.text(Font::Title, x, y, GOLD, tool.name());
        }
        y += title + 2.0 * k;
        y += self.p.block(self.l, Font::Text, [x, y], wide - 40.0 * k, INK, tool.text()) + 5.0 * k;
        if let Some((kind, s)) = spec {
            if s.recipe.is_some() {
                self.recipe(x, y, kind, plan.map_or(100, |p| p.design.speed()));
                y += line;
            }
            let mut parts: Vec<String> = Vec::new();
            let (steam, power) = plan.map_or((s.steam, s.power), |p| (p.design.steam(), p.design.power()));
            for (n, unit) in [(steam, "kW Dampf"), (power, "kW Strom"), (i32::from(s.workers), LEVELS[usize::from(s.crew)]), (s.tons, "t"), (s.upkeep as i32, "Kronen/min")] {
                if n > 0 {
                    parts.push(say!("{} {}", n, unit));
                }
            }
            self.text(Font::Small, x, y + 2.0 * k, PALE, &parts.join("  ·  "));
            y += line;
            if let Some(plan) = plan {
                self.cost(x, y, s.crowns, &plan.design.price(), false);
            } else {
                self.cost(x, y, s.crowns, s.goods, true);
            }
            y += line;
        }
        if let Some(sketch) = sketch {
            for text in &sketch.words {
                self.text(Font::Text, x, y, PALE, text);
                y += line;
            }
            if let Some((crowns, goods)) = &sketch.price {
                self.cost(x, y, *crowns, goods, false);
                y += line;
            }
            if let Some(why) = sketch.why {
                self.text(Font::Text, x, y, RED, why.text());
            }
        }
        if let Some(text) = locked {
            self.text(Font::Text, x, y, RED, &text);
        }
    }
}
