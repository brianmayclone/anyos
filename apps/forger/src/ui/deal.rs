//! What somebody of a village offers: who it is, what they want and give,
//! how good a friend they are and what they have heard.

use alloc::format;
use anyos_std::i18n::{t, tf};

use super::ACCENT;
use crate::icons;
use crate::life::village::{Speech, NAMES};
use crate::paint::Painter;
use crate::state::GameState;

/// Milliseconds an offer stays on the picture.
const LASTS: u32 = 14_000;
const W: i32 = 372;
/// Favours for one mark of friendship.
const STEP: u8 = 2;

/// What the people have heard about another village.
fn rumour(s: &GameState, speech: &Speech) -> Option<alloc::string::String> {
    let (good, there) = speech.rumour?;
    let name = s.sim.world.lines.called(there)?;
    let (x, _, _) = s.player.position();
    let far = (there[0] - x as i32) as f32 / 1000.0;
    let long = format!("{}.{}", far.abs() as i32, (far.abs() * 10.0) as i32 % 10);
    let good = t(crate::block::name(good));
    Some(if far > 0.0 { tf("{} lacks {}, {} km to the east.", &[&name, &good, &long]) } else { tf("{} lacks {}, {} km to the west.", &[&name, &good, &long]) })
}

pub fn draw(s: &GameState) {
    let Some((speech, since)) = &s.deal else { return };
    if anyos_std::sys::uptime_ms().wrapping_sub(*since) > LASTS || s.orders {
        return;
    }
    let c = &s.canvas;
    let p = Painter::new(c);
    let news = rumour(s, speech).filter(|_| !speech.sulks);
    let high = if speech.sulks { 92 } else { 146 } + if news.is_some() { 24 } else { 0 };
    // Beside the person, above the bars.
    let (x, y) = (s.canvas_w as i32 - W - 14, s.canvas_h as i32 - 104 - high);
    p.panel(x, y, W, high, 12, 0xE0242B32, 0xEC171C21);
    c.draw_text(x + 16, y + 12, 0xFFFFFFFF, 1, 16, NAMES[speech.name as usize]);
    let wide = libanyui_client::measure_text(NAMES[speech.name as usize], 1, 16).0 as i32;
    c.draw_text(x + 24 + wide, y + 15, 0xFFB8C2C9, 1, 13, t(speech.trade.name()));
    for i in 0..5 {
        let full = speech.friend >= i * STEP + 1;
        p.fill(x + W - 86 + i as i32 * 14, y + 17, 9, 9, 4, if full { ACCENT } else { 0x38FFFFFF });
    }
    if speech.sulks {
        c.draw_text(x + 16, y + 42, 0xFFE4E9EC, 1, 13, t("I do not deal with somebody who tears down our houses."));
        c.draw_text(x + 16, y + 62, 0xFFB8C2C9, 1, 12, t("Anger fades with time."));
        return;
    }
    let f = speech.favour;
    let has = s.inventory.count(f.want.0);
    let enough = has >= f.want.1;
    let side = |x: i32, title: &str, (id, count): (crate::block::Id, u16)| {
        p.fill(x, y + 42, 162, 58, 8, 0x28FFFFFF);
        p.image(x + 8, y + 42 + (58 - icons::SIZE as i32) / 2, icons::SIZE, s.icons.get(id), false);
        let at = x + 18 + icons::SIZE as i32;
        c.draw_text(at, y + 50, 0xFFB8C2C9, 1, 12, title);
        c.draw_text(at, y + 65, 0xFFFFFFFF, 1, 14, &format!("{} ×", count));
        c.draw_text(at, y + 82, 0xFFE4E9EC, 1, 11, t(crate::block::name(id)));
    };
    side(x + 14, t(if speech.thanks { "Received" } else { "Wants" }), f.want);
    side(x + W - 176, t(if speech.thanks { "For you" } else { "Gives" }), f.give);
    let line = if speech.thanks {
        let (x, _, z) = s.player.position();
        let lit = s.sim.world.village(x as i32, z as i32).is_some_and(|v| s.sim.world.lit(v.pos));
        alloc::string::String::from(t(if lit { "Thank you! And thank you for the light." } else { "Thank you! Come back soon." }))
    } else if enough {
        alloc::string::String::from(t("Right-click once more to swap."))
    } else {
        tf("You have {} of {}.", &[&has, &f.want.1])
    };
    c.draw_text(x + 16, y + 112, 0xFFE4E9EC, 1, 13, &line);
    if let Some(news) = news {
        c.draw_text(x + 16, y + 136, 0xFFB8C2C9, 1, 12, &news);
    }
}
