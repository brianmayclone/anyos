//! The end of the campaign over the running world: the title, how the land
//! goes on, and who made the game.

use anyos_std::i18n::t;

use crate::campaign::sun::Finale;
use crate::credits::{self, Line};
use crate::paint::{wrap, Painter};
use crate::story::curtain::{self, Part};
use crate::story::epilogue;

/// Height of the dark bands above and below.
const BAND: i32 = 58;
const WIDE: i32 = 620;

fn faded(color: u32, k: f32) -> u32 {
    ((255.0 * k.clamp(0.0, 1.0)) as u32) << 24 | color & 0xFF_FFFF
}

pub fn draw(p: &Painter, w: i32, h: i32, f: &Finale) {
    let Some((part, clear)) = f.part() else { return };
    let middle = w / 2;
    p.fill(0, 0, w, BAND, 0, 0xFF000000);
    p.fill(0, h - BAND, w, BAND, 0, 0xFF000000);
    let dark = curtain::dark(f.age());
    if dark > 0.0 {
        p.fill(0, 0, w, h, 0, faded(0, dark));
    }
    match part {
        Part::Title => {
            p.fill(0, h / 2 - 54, w, 92, 0, faded(0, clear * 0.42));
            p.text_middle(middle, h / 2 - 40, 15, faded(0xD8C9A8, clear), t("The last rail"));
            p.text_middle(middle, h / 2 - 16, 34, faded(0xFFFFFF, clear), t(epilogue::title(f.end)));
        }
        Part::Line(i) => {
            let lines = wrap(t(f.lines.get(i).copied().unwrap_or("")), 18, WIDE.min(w - 60));
            let tall = lines.len() as i32 * 26 + 24;
            let top = h - BAND - tall - 14;
            p.fill(0, top, w, tall, 0, faded(0, clear * 0.5));
            for (k, line) in lines.iter().enumerate() {
                p.text_middle(middle, top + 12 + k as i32 * 26, 18, faded(0xFFFFFF, clear), line);
            }
        }
        Part::Names(far) => {
            p.fill(0, BAND, w, h - BAND * 2, 0, faded(0, clear * 0.62));
            let mut rows = alloc::vec::Vec::new();
            for line in credits::lines() {
                match line {
                    Line::Head(head) => rows.push((38, 13, 0xD8C9A8, alloc::string::String::from(head))),
                    Line::Text(text) => rows.extend(wrap(text, 15, WIDE.min(w - 60)).into_iter().map(|l| (22, 15, 0xFFFFFF, l))),
                }
            }
            let tall: i32 = rows.iter().map(|r| r.0).sum();
            let (low, high) = (BAND + 4, h - BAND - 24);
            let mut y = high - ((high - low + tall) as f32 * far) as i32;
            for (step, size, color, text) in &rows {
                y += step;
                // They come out of the lower band and go into the upper one.
                let edge = ((y - low).min(high - y) as f32 / 40.0).clamp(0.0, 1.0);
                if edge > 0.0 {
                    p.text_middle(middle, y, *size, faded(*color, clear * edge), text);
                }
            }
        }
    }
    p.text_right(w - 20, h - BAND / 2 - 8, 12, 0xFF8A9096, t(crate::touch::say("Esc closes this.")));
}
