//! The page of a laboratory: the flask with its colour, heat and sourness,
//! what is in it, what can be added, and a notebook with what is known.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::{bag_origin, fitted, hit, BAG_H, BAG_W};
use crate::block;
use crate::icons::{self, Icons};
use crate::inventory::Inventory;
use crate::lab::{Deed, Stuff, Vessel, REACTIONS, ROOM};
use crate::paint::{mix, Painter, ACCENT};

/// What fits into the flask.
const ADDS: [block::Id; 20] = [
    block::IRON_ORE, block::GOLD_ORE, block::COBBLESTONE, block::SAND, block::MEAT, block::ASH, block::SALT, block::SULFUR,
    block::LIME, block::ACID, block::LYE, block::IRON, block::GOLD, block::CLAY, block::GLASS, block::STONE,
    block::SHED, block::SHED_LARGE, block::SHED_HUGE, block::CHITIN,
];
const SOFT: u32 = 0xFFA8B0B8;
const GRID: (i32, i32) = (414, 78);
const CELL: (i32, i32) = (68, 48);
const FLASK: (i32, i32) = (24, 78);
const BUTTONS_Y: i32 = 322;
const NOTES_Y: i32 = 366;

/// Buttons in a row: x, width, words and deed.
fn buttons() -> [(i32, i32, &'static str, Deed); 6] {
    [
        (18, 70, t("Burner off"), Deed::Burner(0)),
        (92, 92, t("Small flame"), Deed::Burner(1)),
        (188, 92, t("Strong flame"), Deed::Burner(2)),
        (300, 104, t("Add water"), Deed::Water),
        (414, 132, t("Take what is done"), Deed::Take),
        (554, 132, t("Pour away"), Deed::Pour),
    ]
}

pub fn click(w: u32, h: u32, x: i32, y: i32) -> Option<Deed> {
    let (ox, oy) = bag_origin(w, h);
    let (x, y) = (x - ox, y - oy);
    if let Some(i) = hit(x - GRID.0, y - GRID.1, CELL.0, CELL.1, 4, ADDS.len()) {
        return Some(Deed::Add(ADDS[i]));
    }
    buttons().into_iter().find(|b| (BUTTONS_Y..BUTTONS_Y + 28).contains(&y) && (b.0..b.0 + b.1).contains(&x)).map(|b| b.3)
}

/// The juice of red cabbage: red in acid, blue when neutral, yellow in lye.
pub fn color(v: &Vessel) -> u32 {
    const JUICE: [u32; 6] = [0xE0D8343A, 0xE0D8629A, 0xE08A62C0, 0xE04A78C8, 0xE03FA06A, 0xE0D8C23C];
    let k = (v.ph().unwrap_or(7.0) / 14.0 * 5.0).clamp(0.0, 4.99);
    mix(JUICE[k as usize], JUICE[k as usize + 1], k - k as usize as f32)
}

pub fn draw(c: &libanyui_client::Canvas, w: u32, h: u32, v: &Vessel, inventory: &Inventory, icons: &Icons, now: u32) {
    let (ox, oy) = bag_origin(w, h);
    let p = Painter::new(c);
    p.panel(ox, oy, BAG_W, BAG_H, 14, 0xF0242B32, 0xF6171C21);
    p.frame(ox, oy, BAG_W, BAG_H, 14, 1.0, 0x30FFFFFF);
    c.draw_text(ox + 18, oy + 14, 0xFFFFFFFF, 1, 18, t("Laboratory"));
    c.draw_text(ox + 18, oy + 44, SOFT, 1, 12, t("Fill the flask, heat it and watch what happens. Too much at once boils over."));
    let close = t("E   Close");
    c.draw_text(ox + BAG_W - 18 - crate::paint::width(close, 12), oy + 18, SOFT, 1, 12, close);
    flask(&p, ox + FLASK.0, oy + FLASK.1, v, now);
    contents(c, &p, ox + 236, oy + 78, v);
    for (i, id) in ADDS.into_iter().enumerate() {
        let (x, y) = (ox + GRID.0 + i as i32 % 4 * CELL.0, oy + GRID.1 + i as i32 / 4 * CELL.1);
        let n = inventory.count(id);
        p.fill(x, y, CELL.0 - 4, CELL.1 - 3, 7, if n > 0 { 0x24FFFFFF } else { 0x0CFFFFFF });
        p.image(x + 5, y - 1, icons::SIZE, icons.get(id), n == 0);
        let count = format!("{}", n);
        c.draw_text(x + CELL.0 - 9 - crate::paint::width(&count, 11), y + 14, if n > 0 { 0xFFFFFFFF } else { 0xFF7C868E }, 1, 11, &count);
        let (size, name) = fitted(t(block::name(id)), CELL.0 - 10);
        c.draw_text(x + 4, y + 31, if n > 0 { 0xFFE4E8EA } else { 0xFF7C868E }, 1, size, &name);
    }
    for (x, wide, words, deed) in buttons() {
        let on = deed == Deed::Burner(v.burner);
        p.fill(ox + x, oy + BUTTONS_Y, wide, 28, 8, if on { 0x60FFFFFF } else { 0x28FFFFFF });
        if on {
            p.frame(ox + x, oy + BUTTONS_Y, wide, 28, 8, 1.5, ACCENT);
        }
        let (size, words) = if crate::paint::width(words, 12) <= wide - 10 { (12, String::from(words)) } else { fitted(words, wide - 8) };
        c.draw_text(ox + x + (wide - crate::paint::width(&words, size)) / 2, oy + BUTTONS_Y + 7, 0xFFFFFFFF, 1, size, &words);
    }
    c.draw_text(ox + 18, oy + NOTES_Y, 0xFFFFFFFF, 1, 13, t("Notebook"));
    for (i, r) in REACTIONS.iter().enumerate() {
        let (x, y) = (ox + 18 + i as i32 % 2 * 344, oy + NOTES_Y + 21 + i as i32 / 2 * 19);
        let side = |list: &[(Stuff, f32)]| list.iter().fold(String::new(), |text, (s, n)| {
            let gap = if text.is_empty() { "" } else { " + " };
            let count = if *n > 1.0 { format!("{} ", *n as u32) } else { String::new() };
            format!("{}{}{}{}", text, gap, count, t(s.name()))
        });
        let gives = if r.gives.is_empty() { String::from(t("nothing")) } else { side(r.gives) };
        let ready = v.heat >= r.from && r.needs.iter().all(|(s, _)| v.amount(*s) > 0.0);
        let from = if r.from > 0.0 { format!("  {} °C", r.from as u32) } else { String::new() };
        let (size, line) = fitted(&format!("{} → {}{}", side(r.needs), gives, from), 336);
        c.draw_text(x, y, if ready { 0xFFFFFFFF } else { 0xFF98A2AA }, 1, size, &line);
    }
}

/// The vessel from the side, over its burner, with a thermometer beside it.
fn flask(p: &Painter, x: i32, y: i32, v: &Vessel, now: u32) {
    p.panel(x - 6, y, 200, 232, 10, 0x30000000, 0x18000000);
    let (cx, cy, r) = (x + 74, y + 112, 58);
    let part = (v.full() / ROOM).clamp(0.0, 1.0);
    // The height at which a ball is filled that far, near enough.
    let level = if part > 0.0 { cy + r - 4 - (part * (r * 2 - 14) as f32) as i32 } else { cy + r };
    let dry = v.wet() <= 0.05;
    let juice = if dry { if v.heat > 500.0 { 0xF0F08A3C } else { 0xF0887868 } } else { color(v) };
    for row in -r..=r {
        let half = crate::math::sqrt((r * r - row * row) as f32) as i32;
        let line = cy + row;
        p.fill(cx - half, line, half * 2, 1, 0, 0x16E8F4FF);
        // A moving surface while it bubbles.
        if line >= level && half > 3 {
            p.fill(cx - half + 3, line, half * 2 - 6, 1, 0, juice);
        }
        for side in [-1, 1] {
            p.fill(cx + side * half - (side > 0) as i32 * 2, line, 2, 1, 0, 0x90DCEBF5);
        }
    }
    // The neck stands open.
    p.fill(cx - 15, cy - r - 34, 30, 38, 2, 0x16E8F4FF);
    p.fill(cx - 16, cy - r - 34, 2, 36, 0, 0x90DCEBF5);
    p.fill(cx + 14, cy - r - 34, 2, 36, 0, 0x90DCEBF5);
    p.fill(cx - 20, cy - r - 37, 40, 4, 2, 0xB0DCEBF5);
    p.fill(cx - 36, cy - 30, 7, 26, 3, 0x50FFFFFF);
    let bubbles = (v.fizz * 14.0) as i32;
    for i in 0..bubbles {
        let t = (now / 6 + i as u32 * 97) % 200;
        let (bx, by) = (cx + (i * 37 % 74) - 37, cy + r - 12 - (t as i32 * (cy + r - level) / 200));
        let size = 3 + i % 4;
        if by > level && (bx - cx) * (bx - cx) + (by - cy) * (by - cy) < (r - 8) * (r - 8) {
            p.fill(bx, by, size, size, size / 2, 0x80FFFFFF);
        }
    }
    // Burner and flame.
    p.fill(cx - 7, y + 206, 14, 20, 2, 0xFF7E8A94);
    p.fill(cx - 22, y + 222, 44, 6, 3, 0xFF5C666E);
    p.fill(cx - 48, y + 176, 96, 3, 1, 0xFF7E8A94);
    if v.burner > 0 {
        let tall = v.burner as i32 * 11 + ((now / 90) % 3) as i32;
        for k in 0..tall {
            let half = ((tall - k) * 7 / tall).max(1);
            p.fill(cx - half, y + 206 - k, half * 2, 1, 0, if k < tall / 3 { 0xE05A9CF0 } else { 0xD0F6A040 });
        }
    }
    let (tx, high) = (x + 158, 150);
    p.fill(tx, y + 14, 10, high, 5, 0x40FFFFFF);
    // Low degrees take more room than high ones.
    let share = |heat: f32| if heat <= 100.0 { heat / 200.0 } else { 0.5 + (heat - 100.0) / 1600.0 };
    let full = (share(v.heat).clamp(0.02, 1.0) * (high - 4) as f32) as i32;
    p.fill(tx + 2, y + 12 + high - full, 6, full, 3, 0xFFE8806A);
    p.text_middle(tx + 5, y + 172, 12, 0xFFFFFFFF, &format!("{} °C", (v.heat + 0.5) as u32));
}

fn contents(c: &libanyui_client::Canvas, p: &Painter, x: i32, y: i32, v: &Vessel) {
    p.panel(x, y, 166, 232, 10, 0x30000000, 0x18000000);
    c.draw_text(x + 10, y + 8, 0xFFFFFFFF, 1, 13, t("In the flask"));
    if v.stuff.is_empty() {
        c.draw_text(x + 10, y + 30, SOFT, 1, 12, t("Nothing yet"));
    }
    for (i, (s, n)) in v.stuff.iter().take(8).enumerate() {
        let line = y + 30 + i as i32 * 19;
        let tenths = (n * 10.0 + 0.5) as u32;
        let count = format!("{}.{}", tenths / 10, tenths % 10);
        let (size, name) = fitted(t(s.name()), 104);
        c.draw_text(x + 10, line, 0xFFE4E8EA, 1, size.max(11), &name);
        c.draw_text(x + 156 - crate::paint::width(&count, 12), line, 0xFFFFFFFF, 1, 12, &count);
    }
    if let Some(ph) = v.ph() {
        // The scale in its own colours, and a mark where it is.
        let probe = |ph: f32| {
            let x = (7.0 - ph) / 6.5;
            let share = x * x;
            let mut v = Vessel::default();
            v.stuff.insert(if x > 0.0 { Stuff::Acid } else { Stuff::Lye }, share);
            v.stuff.insert(Stuff::Water, 1.0 - share);
            color(&v)
        };
        for i in 0..72 {
            p.fill(x + 10 + i * 2, y + 208, 2, 8, 0, probe(0.6 + i as f32 / 72.0 * 12.8));
        }
        let at = x + 10 + (ph / 14.0 * 142.0) as i32;
        p.fill(at - 1, y + 204, 3, 16, 1, 0xFFFFFFFF);
        let tenths = (ph * 10.0 + 0.5) as u32;
        c.draw_text(x + 10, y + 187, SOFT, 1, 11, &tf("Acidity: pH {}", &[&format!("{}.{}", tenths / 10, tenths % 10)]));
    }
}
