//! The page of a research desk: a map of all topics, and what the chosen one
//! still asks for.

use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::{bag_origin, fitted, BAG_H, BAG_W};
use crate::block;
use crate::icons::{self, Icons};
use crate::inventory::Inventory;
use crate::paint::{width, wrap, Painter, ACCENT};
use crate::research::{Deed, Research, Topic, STUDIES};

const SOFT: u32 = 0xFFA8B0B8;
const LINE: u32 = 0x38FFFFFF;
/// Place of every topic on the map: column and row.
const PLACES: [(i32, i32); STUDIES.len()] = [
    (0, 1), (1, 0), (1, 1), (1, 2), (2, 2), (2, 0), (2, 1), (2, 3),
    (3, 3), (4, 2), (5, 2), (3, 1), (4, 1), (6, 1), (5, 3), (7, 2),
];
const MAP: (i32, i32) = (18, 76);
const STEP: (i32, i32) = (93, 44);
const NODE: (i32, i32) = (88, 34);
const DETAIL_Y: i32 = 264;
const FINISH: (i32, i32) = (170, 34);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Click {
    Look(u8),
    Finish,
}

fn node(i: usize) -> (i32, i32) {
    (MAP.0 + PLACES[i].0 * STEP.0, MAP.1 + PLACES[i].1 * STEP.1)
}

fn finish() -> (i32, i32) {
    (BAG_W - 18 - FINISH.0, BAG_H - 18 - FINISH.1)
}

pub fn click(w: u32, h: u32, x: i32, y: i32) -> Option<Click> {
    let (ox, oy) = bag_origin(w, h);
    let inside = |(l, t): (i32, i32), (wide, high): (i32, i32)| (l..l + wide).contains(&(x - ox)) && (t..t + high).contains(&(y - oy));
    if inside(finish(), FINISH) {
        return Some(Click::Finish);
    }
    (0..STUDIES.len()).find(|&i| inside(node(i), NODE)).map(|i| Click::Look(i as u8))
}

fn deed(d: Deed, n: u32, so_far: u32) -> String {
    let words = match d {
        Deed::Substances => "Make {} different substances in the flask",
        Deed::SteamWay => "Drive {} kilometres under steam",
        Deed::PowerHours => "Keep an electric lamp burning for {} hours of the world",
        Deed::Depth => "Go {} blocks below the surface",
        Deed::Villages => "Visit {} villages",
        Deed::QuietMinutes => "Run a reactor for {} minutes without an alarm",
        Deed::Supplied => "Give villages {} megawatt hours",
    };
    format!("{}  ({}/{})", tf(words, &[&format!("{}", n)]), so_far.min(n), n)
}

pub fn draw(c: &libanyui_client::Canvas, w: u32, h: u32, research: &Research, topic: u8, inventory: &Inventory, icons: &Icons) {
    let (ox, oy) = bag_origin(w, h);
    let p = Painter::new(c);
    p.panel(ox, oy, BAG_W, BAG_H, 14, 0xF0242B32, 0xF6171C21);
    p.frame(ox, oy, BAG_W, BAG_H, 14, 1.0, 0x30FFFFFF);
    c.draw_text(ox + 18, oy + 14, 0xFFFFFFFF, 1, 18, t("Research desk"));
    c.draw_text(ox + 18, oy + 44, SOFT, 1, 12, t("Every topic needs samples, and things you have seen or done yourself."));
    let close = t("E   Close");
    c.draw_text(ox + BAG_W - 18 - width(close, 12), oy + 18, SOFT, 1, 12, close);
    let chosen = topic as usize % STUDIES.len();
    // First all ways, then those to the chosen topic over them.
    for bright in [false, true] {
        for (i, s) in STUDIES.iter().enumerate().filter(|(i, _)| !bright || *i == chosen) {
            s.after.iter().for_each(|from| way(&p, ox, oy, *from as usize, i, if bright { ACCENT } else { LINE }));
        }
    }
    for (i, s) in STUDIES.iter().enumerate() {
        let (x, y) = (ox + node(i).0, oy + node(i).1);
        let known = research.knows(s.topic);
        let open = known || s.after.iter().all(|t| research.knows(*t));
        p.fill(x, y, NODE.0, NODE.1, 8, 0xFF1C2228);
        p.fill(x, y, NODE.0, NODE.1, 8, if known { 0x58FFFFFF } else if open { 0x26FFFFFF } else { 0x0CFFFFFF });
        if i == chosen {
            p.frame(x, y, NODE.0, NODE.1, 8, 1.5, ACCENT);
        }
        let room = NODE.0 - if known { 20 } else { 6 };
        let (size, name) = fitted(t(s.name), room);
        c.draw_text(x + (room + 6 - width(&name, size)) / 2, y + 11, if open { 0xFFFFFFFF } else { 0xFF7C868E }, 1, size, &name);
        if known {
            tick(&p, x + NODE.0 - 15, y + 12);
        }
    }
    detail(c, &p, ox, oy, research, chosen, inventory, icons);
}

/// Right angles from the end of one topic to the begin of the next.
fn way(p: &Painter, ox: i32, oy: i32, from: usize, to: usize, color: u32) {
    let (a, b) = (node(from), node(to));
    let (x0, y0) = (ox + a.0 + NODE.0, oy + a.1 + NODE.1 / 2);
    let (x1, y1) = (ox + b.0, oy + b.1 + NODE.1 / 2);
    let bend = x1 - (STEP.0 - NODE.0) / 2;
    p.fill(x0, y0, bend - x0, 1, 0, color);
    p.fill(bend, y0.min(y1), 1, (y1 - y0).abs() + 1, 0, color);
    p.fill(bend, y1, x1 - bend, 1, 0, color);
}

fn tick(p: &Painter, x: i32, y: i32) {
    for i in 0..4 {
        p.fill(x + i, y + 4 + i, 2, 2, 0, 0xFFFFFFFF);
    }
    for i in 0..7 {
        p.fill(x + 3 + i, y + 7 - i, 2, 2, 0, 0xFFFFFFFF);
    }
}

fn detail(c: &libanyui_client::Canvas, p: &Painter, ox: i32, oy: i32, research: &Research, chosen: usize, inventory: &Inventory, icons: &Icons) {
    let study = &STUDIES[chosen];
    let known = research.knows(study.topic);
    let top = oy + DETAIL_Y;
    p.panel(ox + 14, top, BAG_W - 28, BAG_H - DETAIL_Y - 12, 10, 0x30000000, 0x18000000);
    c.draw_text(ox + 26, top + 10, 0xFFFFFFFF, 1, 16, t(study.name));
    for (i, line) in wrap(t(study.hint), 12, BAG_W - 60).iter().take(2).enumerate() {
        c.draw_text(ox + 26, top + 34 + i as i32 * 16, SOFT, 1, 12, line);
    }
    let mut y = top + 72;
    let first: String = study.after.iter().filter(|t| !research.knows(**t)).fold(String::new(), |text, id: &Topic| {
        let gap = if text.is_empty() { "" } else { ", " };
        format!("{}{}{}", text, gap, t(STUDIES[*id as usize].name))
    });
    if !first.is_empty() {
        c.draw_text(ox + 26, y, 0xFFE4E8EA, 1, 12, &tf("Research first: {}", &[&first]));
        y += 22;
    }
    for (i, &(id, n)) in study.samples.iter().enumerate() {
        let x = ox + 26 + i as i32 * 176;
        let has = inventory.count(id);
        let enough = known || has >= n;
        p.fill(x, y, 168, 40, 7, if enough { 0x24FFFFFF } else { 0x0CFFFFFF });
        p.image(x + 5, y + 2, icons::SIZE, icons.get(id), !enough);
        let (size, name) = fitted(t(block::name(id)), 168 - icons::SIZE as i32 - 16);
        c.draw_text(x + 10 + icons::SIZE as i32, y + 6, 0xFFE4E8EA, 1, size, &name);
        let count = if known { format!("{}", n) } else { format!("{}/{}", has.min(n), n) };
        c.draw_text(x + 10 + icons::SIZE as i32, y + 21, if enough { 0xFFFFFFFF } else { SOFT }, 1, 12, &count);
    }
    y += 50;
    for &(d, n) in study.deeds {
        let so_far = research.deeds[d as usize];
        let done = known || so_far >= n;
        p.frame(ox + 26, y, 15, 15, 4, 1.0, 0x80FFFFFF);
        if done {
            tick(p, ox + 29, y + 2);
        }
        c.draw_text(ox + 50, y, if done { 0xFFFFFFFF } else { SOFT }, 1, 12, &deed(d, n, if known { n } else { so_far }));
        y += 22;
    }
    let (x, y) = (ox + finish().0, oy + finish().1);
    let ready = !known && research.missing(study, &|id| inventory.count(id)).next().is_none();
    p.fill(x, y, FINISH.0, FINISH.1, 9, if ready { ACCENT } else { 0x18FFFFFF });
    let words = t(if known { "Known" } else { "Find out" });
    let color = if ready { 0xFF1A1206 } else { 0xFF98A2AA };
    c.draw_text(x + (FINISH.0 - width(words, 14)) / 2, y + 9, color, 1, 14, words);
}
