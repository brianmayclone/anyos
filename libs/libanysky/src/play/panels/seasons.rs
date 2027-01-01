//! Calendar and island-wide supply estimate.
use super::*;
use crate::rules::seasons::{LENGTH, NAMES};

const COLORS: [Color; 4] = [GREEN, GOLD, [1.0, 0.51, 0.24, 1.0], [0.55, 0.83, 1.0, 1.0]];
const EFFECTS: [&str; 4] = [
    "Felder arbeiten 15 % schneller.",
    "Haushalte brauchen 10 % mehr Wasser.",
    "Felder arbeiten 10 % schneller.",
    "Ab Stufe 2 brauchen Häuser 25 % mehr Briketts.",
];

fn quantity(v: u64) -> String {
    let tenths = (v + 50) / 100;
    format!("{}{}{}", tenths / 10, words::comma(), tenths % 10)
}

impl Draw<'_> {
    pub(super) fn almanac(&mut self) {
        let w = &self.s.world;
        let k = self.k;
        if self.s.chosen.and_then(|n| w.building(n)).is_some_and(|b| b.kind == Kind::House) {
            return;
        }
        let i = w.season_index() as usize % 4;
        let y = self.head() + 35.0 * k;
        let mut x = self.width() - 8.0 * k;
        let season = say!("{}  {}", NAMES[i], clock(LENGTH - w.season_elapsed()));
        let title = if w.paper.number == 0 { String::from(words::t("Zeitung")) } else { say!("Zeitung {}", w.paper.number) };
        for (name, window) in [(title.as_str(), Window::Paper), ("Wartung", Window::Maintenance(u16::MAX)), (&season, Window::Seasons)] {
            let width = self.l.width(Font::Small, name) + 15.0 * k;
            x -= width;
            let a = Area::new(x, y, width, 25.0 * k);
            self.p.button(a, self.hot(a), false);
            self.centered(Font::Small, a, if window == Window::Seasons { COLORS[i] } else { INK }, name);
            self.spots.push((a, Act::Open(window)));
            x -= 3.0 * k;
        }
    }

    pub(super) fn seasons(&mut self) {
        let w = &self.s.world;
        let k = self.k;
        let index = w.season_index();
        let season = index as usize % 4;
        let a = self.window(650.0, 346.0, "Jahreszeiten", "");
        self.text(Font::Text, a.x, a.y, INK, &say!("Jahr {}  /  {} in {}", index / 4 + 1, NAMES[(season + 1) % 4], clock(LENGTH - w.season_elapsed())));
        let width = a.w / 4.0;
        for i in 0..4 {
            let x = a.x + i as f32 * width;
            let panel = Area::new(x, a.y + 32.0 * k, width - 5.0 * k, 110.0 * k);
            self.p.fill(panel, if season == i { [0.19,0.15,0.10,0.95] } else { [0.055,0.05,0.045,0.78] });
            self.text(Font::Text, x + 9.0 * k, panel.y + 10.0 * k, COLORS[i], NAMES[i]);
            self.p.block(self.l, Font::Small, [x + 9.0 * k, panel.y + 36.0 * k], panel.w - 18.0 * k, INK, EFFECTS[i]);
            let part = if i == season { w.season_elapsed() as f32 / LENGTH as f32 } else { f32::from(u8::from(i < season)) };
            self.p.bar(Area::new(x + 8.0 * k, panel.y + 92.0 * k, panel.w - 16.0 * k, 8.0 * k), part, COLORS[i]);
        }
        let columns = [0.0, 124.0, 218.0, 310.0, 406.0, 516.0];
        for (x, label) in columns.into_iter().zip(["Ware", "Vorrat", "Zufluss", "Bedarf", "Danach", "Reichweite"]) {
            self.text(Font::Small, a.x + x * k, a.y + 167.0 * k, GOLD, label);
        }
        for (row, good) in [Good::Water, Good::Briquette, Good::Food, Good::Bread].into_iter().enumerate() {
            let (supply, used) = w.forecast(good, index);
            let next = w.forecast(good, index + 1).1;
            let stock = w.stock[good as usize].max(0) as u64;
            let deficit = next.saturating_sub(supply);
            let left = if deficit == 0 { String::from(words::t("gedeckt")) } else { clock(stock * 60_000_000 / deficit) };
            let y = a.y + (190.0 + 26.0 * row as f32) * k;
            let data = [String::from(good.name()), number(stock as i64), quantity(supply), quantity(used), quantity(next), left];
            for (col, value) in data.iter().enumerate() {
                let c = if col < 5 { INK } else if deficit == 0 { GREEN } else { GOLD };
                self.text(Font::Text, a.x + columns[col] * k, y, c, value);
            }
        }
        self.p.block(self.l, Font::Small, [a.x, a.y + 302.0 * k], a.w, PALE,
            "Schätzung pro Minute für diese Insel. Reichweite bei Bedarf der nächsten Jahreszeit und heutigem Zufluss, ohne Handel und Lieferungen.");
    }
}
