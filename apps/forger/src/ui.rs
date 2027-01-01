//! What lies over the picture while playing: the bar with things, health, bag,
//! map and pages. Every page is a module of its own. It shows the state and
//! answers what was clicked; deeds are carried out by `session`.

use anyos_std::i18n::{t, tf};
use alloc::format;

use crate::block;
use crate::paint::{Painter, ACCENT};
use crate::icons::{self, Icons};
use seek::{Seek, Show};
use table::{Table, CELL, CORNER, RECIPE};
use crate::inventory::{on_page, Inventory, HOTBAR_SLOTS, MATERIALS, RECIPES};

#[path = "ui/table.rs"]
pub mod table;
#[path = "ui/seek.rs"]
pub mod seek;
#[path = "ui/grip.rs"]
pub mod grip;
#[path = "ui/needs.rs"]
mod needs;
#[path = "ui/finale.rs"]
pub mod finale;
#[path = "ui/chosen.rs"]
pub mod chosen;
#[path = "ui/crosshair.rs"]
pub mod crosshair;
#[path = "ui/breath.rs"]
mod breath;
#[path = "ui/tome.rs"]
pub mod tome;
#[path = "ui/terminal.rs"]
pub mod terminal;
#[path = "ui/diary.rs"]
pub mod diary;
#[path = "ui/chart.rs"]
pub mod chart;
#[path = "ui/tale.rs"]
pub mod tale;
#[path = "ui/deal.rs"]
mod deal;
#[path = "ui/death.rs"]
pub mod death;
#[path = "ui/place.rs"]
pub mod place;
#[path = "ui/lesson.rs"]
pub mod lesson;
#[path = "ui/desk.rs"]
pub mod desk;
#[path = "ui/panel.rs"]
pub mod panel;
#[path = "ui/ring.rs"]
pub mod ring;
#[path = "ui/prompt.rs"]
mod prompt;
#[path = "ui/bench.rs"]
pub mod bench;

pub fn draw_hud(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    inventory: &Inventory,
    mining_progress: f32,
    target_block: Option<block::Id>,
    backpack: bool,
    vitals: &crate::survival::Vitals,
    submerged: bool,
    captured: bool,
    story: bool,
    rescued: bool,
    fps: Option<u32>,
    icons: &Icons,
    bench: bool,
    known: u32,
    page: u8,
    seek: &Seek,
    size: [i32; 2],
    grip: Option<grip::Grip>,
    goal: Option<&crate::goals::Goal>,
) {
    let cx = canvas_w as i32 / 2;
    if let Some(fps) = fps {
        let text = format!("{} FPS", fps);
        canvas.draw_text(13, 11, 0x90000000, 1, 13, &text);
        canvas.draw_text(12, 10, 0xFFFFFFFF, 1, 13, &text);
    }
    if vitals.survival {
        let y = canvas_h as i32 - 86;
        let x = cx - place::bar_width() / 2;
        bar(canvas, x, y, t("Health"), vitals.health / 100.0, 0xFFE8705A);
        if vitals.deaths > 0 {
            Painter::new(canvas).text_right(x + BAR_W, y - 14, 11, 0xFFD0D6DA, &tf("Deaths: {}", &[&vitals.deaths]));
        }
        breath::draw(canvas, cx + place::bar_width() / 2 - BAR_W, y, &vitals.breath, submerged, anyos_std::sys::uptime_ms());
    }
    draw_hotbar(canvas, canvas_w, canvas_h, inventory, icons);
    if backpack {
        draw_backpack(canvas, canvas_w, canvas_h, inventory, icons, bench, known, page, seek, size, grip);
    } else {
        if let Some(goal) = goal {
            draw_goal(canvas, canvas_w as i32, goal);
        }
        draw_mining_overlay(canvas, canvas_w, canvas_h, mining_progress, target_block);
        if rescued || !captured {
            let text = if rescued {
                t("Rescued to the starting point")
            } else if story {
                t("Click   Look around     E   Inventory     M   Map     J   Diary     H   Helper     Esc   Pause")
            } else {
                t("Click   Look around     E   Inventory     M   Map     H   Helper     Esc   Pause")
            };
            let w = libanyui_client::measure_text(text, 1, 12).0 as i32;
            // Below the middle, so that the picture stays free.
            let y = canvas_h as i32 - 160;
            Painter::new(canvas).fill(cx - w / 2 - 14, y, w + 28, 26, 8, 0xA0161A1E);
            canvas.draw_text(cx - w / 2, y + 6, 0xFFEDF6E8, 1, 12, text);
        }
    }
}

/// The next task in the upper right corner, its hint in as many lines as it takes.
fn draw_goal(c: &libanyui_client::Canvas, w: i32, goal: &crate::goals::Goal) {
    const WIDE: i32 = 236;
    let lines = crate::paint::wrap(t(goal.hint), 12, WIDE - 28);
    let (x, y) = (w - WIDE - 14, 14);
    let h = 38 + lines.len() as i32 * 16;
    let p = Painter::new(c);
    p.panel(x, y, WIDE, h, 10, 0xB8242B32, 0xC4171C21);
    p.fill(x + 12, y + 12, 3, 13, 1, ACCENT);
    c.draw_text(x + 21, y + 10, 0xFFFFFFFF, 1, 14, t(goal.name));
    for (i, line) in lines.iter().enumerate() {
        c.draw_text(x + 14, y + 31 + i as i32 * 16, 0xFFD0D6DA, 1, 12, line);
    }
}

const BAR_W: i32 = 200;

/// A thin bar with its name above, readable on any background.
fn bar(c: &libanyui_client::Canvas, x: i32, y: i32, name: &str, part: f32, color: u32) {
    c.draw_text(x + 1, y - 13, 0x90000000, 1, 11, name);
    c.draw_text(x, y - 14, 0xFFFFFFFF, 1, 11, name);
    let p = Painter::new(c);
    p.fill(x, y + 2, BAR_W, 6, 3, 0x80101418);
    p.fill(x, y + 2, ((BAR_W as f32 * part.clamp(0.0, 1.0)) as i32).max(6), 6, 3, color);
}

/// Size of the pages with a fixed picture: laboratory and control panels.
const BAG_W: i32 = 776;
const BAG_H: i32 = 640;
const TAB_W: i32 = 124;
const TAB_H: i32 = 28;

pub fn table(w: u32, h: u32, page: u8, size: [i32; 2]) -> Table {
    Table::new(w as i32, h as i32, page > 0, MATERIALS.len(), TAB_W * 3 + 36, size)
}

/// Whether the wheel moves the list below the mouse. Else it is free for the
/// slots.
pub fn rolls(s: &crate::state::GameState) -> bool {
    let (x, y, _) = s.canvas.get_mouse();
    let table = table(s.canvas_w, s.canvas_h, s.page, s.settings.bag);
    table.holds(x, y) && table.bar(s.seek.shown().len()).is_some()
}

/// Catch an edge of the bag. False if there is none.
pub fn catch(s: &mut crate::state::GameState, x: i32, y: i32) -> bool {
    let table = table(s.canvas_w, s.canvas_h, s.page, s.settings.bag);
    let edge = table.edge(x, y).filter(|_| !crate::touch::on());
    s.grip = edge.map(|edge| grip::Grip::new(edge, [x, y], [table.wide, table.high], s.settings.bag));
    s.grip.is_some()
}

/// The held edge follows the mouse until it is let go, then the size is kept.
pub fn pull(s: &mut crate::state::GameState) {
    let Some(grip) = s.grip else { return };
    let (x, y, held) = s.canvas.get_mouse();
    let open = s.backpack && s.lab.is_none();
    if open {
        let wish = grip.pull([x, y]);
        let table = table(s.canvas_w, s.canvas_h, s.page, wish);
        // Not more than the picture has room for, or the way back is long.
        let shown = [table.wide, table.high];
        s.settings.bag = [0, 1].map(|i| if grip.edge()[i] != 0 && wish != grip.wish() { shown[i] } else { wish[i] });
    }
    if held == 0 || !open {
        s.grip = None;
        if s.settings.bag != grip.wish() {
            s.settings.keep_bag();
        }
    }
}

fn bag_origin(w: u32, h: u32) -> (i32, i32) {
    ((w as i32 - BAG_W) / 2, ((h as i32 - 60 - BAG_H) / 2).max(4))
}

/// Which cell of a table with cells of `cw` by `ch` lies at `x`, `y`.
fn hit(x: i32, y: i32, cw: i32, ch: i32, columns: i32, count: usize) -> Option<usize> {
    let inside = x >= 0 && y >= 0 && x < columns * cw && x % cw < cw - 4 && y % ch < ch - 3;
    let i = (y / ch * columns + x / cw) as usize;
    (inside && i < count).then_some(i)
}

/// Things on a page of the bag.
fn count(page: u8) -> usize {
    if page == 0 { MATERIALS.len() } else { on_page(page == 2).count() }
}

/// Keep the list of the bag up to date, before it is drawn.
pub fn follow(seek: &mut Seek, open: bool, page: u8, inventory: &Inventory, bench: bool, known: u32) {
    if !open {
        return seek.shut();
    }
    let name = |id: block::Id| alloc::string::String::from(t(block::name(id)));
    let recipes: alloc::vec::Vec<usize> = on_page(page == 2).collect();
    let other = seek.follow(page, count(page), anyos_std::sys::uptime_ms(), |i| {
        if page == 0 {
            return (name(MATERIALS[i]), Default::default(), inventory.count(MATERIALS[i]) > 0);
        }
        let r = &RECIPES[recipes[i]];
        let needs = r.needs.iter().map(|(id, _)| name(*id) + " ").collect();
        (name(r.product), needs, inventory.can_craft(r, bench, known))
    });
    if other {
        table::back();
    }
}

/// The line below the tabs: the search on the left, then what is shown.
const SEEK: (i32, i32) = (45, 26);

fn show_names(page: u8) -> [&'static str; 3] {
    if page == 0 { [t("All"), t("In the bag"), t("Missing")] } else { [t("All"), t("Can be made"), t("Not yet")] }
}

/// Left edge and width of the search and of the three buttons beside it.
fn seek_places(table: &Table, page: u8) -> [(i32, i32); 4] {
    let wide = show_names(page).map(|name| crate::paint::width(name, 12) + 18);
    let left = table.x + 18;
    let field = (table.wide - 36 - 8 - wide.iter().sum::<i32>()).clamp(80, 170);
    let mut x = left + field + 8;
    let [a, b, c] = wide.map(|w| {
        x += w;
        (x - w, w)
    });
    [(left, field), a, b, c]
}

#[allow(clippy::too_many_arguments)]
pub fn inventory_click(inventory: &mut Inventory, page: &mut u8, seek: &mut Seek, bench: bool, known: u32, table: &Table, x: i32, y: i32) -> Option<usize> {
    let left = x - table.x - 18;
    seek.writes = false;
    if (12..12 + TAB_H).contains(&(y - table.y)) && (0..TAB_W * 3).contains(&left) {
        *page = (left / TAB_W) as u8;
        table::back();
        return None;
    }
    if (SEEK.0..SEEK.0 + SEEK.1).contains(&(y - table.y)) {
        match seek_places(table, *page).iter().position(|(from, wide)| (*from..from + wide).contains(&x)) {
            Some(0) => seek.writes = true,
            Some(i) => seek.show = Show::ALL[i - 1],
            None => {}
        }
        return None;
    }
    let chosen = *seek.shown().get(table.at(x, y, seek.shown().len())?)?;
    if *page == 0 {
        inventory.bind(MATERIALS[chosen]);
        return None;
    }
    let recipe = on_page(*page == 2).nth(chosen)?;
    inventory.craft(recipe, bench, known).then_some(recipe)
}

/// The right button on a recipe: what it makes goes to the chosen slot, if
/// there is any in the bag.
pub fn to_slot(inventory: &mut Inventory, page: u8, seek: &Seek, table: &Table, x: i32, y: i32) -> bool {
    let shown = seek.shown();
    let recipe = table.at(x, y, shown.len()).filter(|_| page > 0).and_then(|i| on_page(page == 2).nth(shown[i]));
    recipe.is_some_and(|r| inventory.bind(RECIPES[r].product))
}

/// The search and the choice of what is shown. Returns where they end.
fn draw_seek(p: &Painter, table: &Table, page: u8, seek: &Seek, age: u32) -> i32 {
    let [(x, wide), shows @ ..] = seek_places(table, page);
    let y = table.y + SEEK.0;
    crate::touch::field([x, y, wide, SEEK.1], seek.writes, &seek.text, seek::MOST);
    p.fill(x, y, wide, SEEK.1, 7, 0x70000000);
    p.frame(x, y, wide, SEEK.1, 7, 1.0, if seek.writes { ACCENT } else { 0x48FFFFFF });
    // The end of what is written stays in view.
    let mut text = seek.text.as_str();
    while crate::paint::width(text, 12) > wide - 20 {
        let mut rest = text.chars();
        rest.next();
        text = rest.as_str();
    }
    if text.is_empty() {
        p.running(x + 9, y + 6, wide - 18, 12, 0xFF8D969E, t(crate::touch::say("Search   Tab")), age);
    } else {
        p.canvas.draw_text(x + 9, y + 6, 0xFFFFFFFF, 1, 12, text);
    }
    if seek.writes && anyos_std::sys::uptime_ms() / 500 % 2 == 0 {
        p.fill(x + 9 + crate::paint::width(text, 12), y + 5, 2, 16, 0, ACCENT);
    }
    let all = shows.iter().map(|(_, w)| w).sum();
    p.fill(shows[0].0, y, all, SEEK.1, 7, 0x40000000);
    for (((x, wide), show), name) in shows.into_iter().zip(Show::ALL).zip(show_names(page)) {
        let chosen = seek.show == show;
        if chosen {
            p.fill(x + 2, y + 2, wide - 4, SEEK.1 - 4, 5, 0x40FFFFFF);
        }
        p.canvas.draw_text(x + 9, y + 6, if chosen { 0xFFFFFFFF } else { 0xFFA8B0B8 }, 1, 12, name);
    }
    shows[0].0 + all
}

#[allow(clippy::too_many_arguments)]
fn draw_backpack(c: &libanyui_client::Canvas, w: u32, h: u32, inventory: &Inventory, icons: &Icons, bench: bool, known: u32, page: u8, seek: &Seek, size: [i32; 2], grip: Option<grip::Grip>) {
    let table = table(w, h, page, size);
    let (ox, oy) = (table.x, table.y);
    let p = Painter::new(c);
    p.panel(ox, oy, table.wide, table.high, 14, 0xE8242B32, 0xF0171C21);
    p.frame(ox, oy, table.wide, table.high, 14, 1.0, 0x30FFFFFF);
    let (mx, my, _) = c.get_mouse();
    if !crate::touch::on() {
        draw_edges(&p, &table, grip.map(|g| g.edge()).or_else(|| table.edge(mx, my)));
    }
    p.fill(ox + 18, oy + 12, TAB_W * 3, TAB_H, 8, 0x40000000);
    for (i, name) in [t("Supplies"), t("Crafting"), t("Technology")].into_iter().enumerate() {
        let x = ox + 18 + i as i32 * TAB_W;
        let chosen = page as usize == i;
        if chosen {
            p.fill(x + 2, oy + 14, TAB_W - 4, TAB_H - 4, 6, 0x40FFFFFF);
        }
        let nw = libanyui_client::measure_text(name, 1, 14).0 as i32;
        c.draw_text(x + (TAB_W - nw) / 2, oy + 18, if chosen { 0xFFFFFFFF } else { 0xFFA8B0B8 }, 1, 14, name);
    }
    let close = t(crate::touch::say("E   Close"));
    let cw = libanyui_client::measure_text(close, 1, 12).0 as i32;
    c.draw_text(ox + table.wide - 18 - cw, oy + 19, 0xFFA8B0B8, 1, 12, close);
    let slot = tf(crate::touch::say("1–9, mouse wheel   Choose a slot     Click   Put material on slot {}"), &[&format!("{}", inventory.selected_slot() + 1)]);
    let note = match (page > 0, bench) {
        (false, _) => slot.as_str(),
        (_, true) => t("At the workbench"),
        _ => t("The quiet ones need a workbench close by"),
    };
    let age = seek.age(anyos_std::sys::uptime_ms());
    let from = draw_seek(&p, &table, page, seek, age) + 16;
    let room = ox + table.wide - 18 - from;
    if room >= 60 {
        p.running(from, oy + SEEK.0 + 6, room, 12, 0xFFA8B0B8, note, age);
    }
    let shown = seek.shown();
    if shown.is_empty() {
        p.text_middle(ox + table.wide / 2, oy + table::TOP + 40, 14, 0xFFA8B0B8, t("Nothing found"));
    }
    if let Some((x, y, long)) = table.bar(shown.len()) {
        p.fill(x, y, 4, long, 2, 0x70FFFFFF);
    }
    if page > 0 {
        draw_recipes(&p, &table, inventory, icons, bench, known, page == 2, seek, age);
        let below = table.at(mx, my, shown.len()).filter(|_| grip.is_none() && !crate::touch::on());
        if let Some(recipe) = below.and_then(|i| on_page(page == 2).nth(shown[i])) {
            needs::draw(&p, (mx, my), &RECIPES[recipe], inventory, icons);
        }
        return;
    }
    let first = table.first(shown.len());
    for (i, id) in shown.iter().map(|&i| MATERIALS[i]).enumerate() {
        let Some((x, y)) = table.place(i, first) else { continue };
        let n = inventory.count(id);
        let (w, h) = (table.cell.0 - 4, CELL.1 - 3);
        p.fill(x, y, w, h, 7, if n > 0 { 0x20FFFFFF } else { 0x0CFFFFFF });
        if inventory.selected_block() == Some(id) {
            p.frame(x, y, w, h, 7, 2.0, ACCENT);
        }
        p.image(x + 4, y, icons::SIZE, icons.get(id), n == 0);
        let count = format!("{}", n);
        let cw = libanyui_client::measure_text(&count, 1, 12).0 as i32;
        c.draw_text(x + w - 6 - cw, y + 19, if n > 0 { 0xFFFFFFFF } else { 0xFF7C868E }, 1, 12, &count);
        label(&p, x + 4, y + 34, w - 8, if n > 0 { 0xFFE4E8EA } else { 0xFF7C868E }, t(block::name(id)), age);
    }
}

/// The corner to pull at, and in colour what the mouse would catch.
fn draw_edges(p: &Painter, table: &Table, edge: Option<[i32; 2]>) {
    let (x, y, w, h) = (table.x, table.y, table.wide, table.high);
    let color = if edge.is_some_and(|e| e[0] != 0 && e[1] != 0) { ACCENT } else { 0x70FFFFFF };
    for step in [5, 9] {
        for i in 0..=step {
            p.fill(x + w - 4 - i, y + h - 4 - step + i, 2, 1, 0, color);
        }
    }
    let Some([side, down]) = edge else { return };
    if side != 0 {
        p.fill(if side < 0 { x } else { x + w - 2 }, y + CORNER, 2, h - 2 * CORNER, 1, ACCENT);
    }
    if down != 0 {
        p.fill(x + CORNER, if down < 0 { y } else { y + h - 2 }, w - 2 * CORNER, 2, 1, ACCENT);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_recipes(p: &Painter, table: &Table, inventory: &Inventory, icons: &Icons, bench: bool, known: u32, technology: bool, seek: &Seek, age: u32) {
    let first = table.first(seek.shown().len());
    let recipes: alloc::vec::Vec<usize> = on_page(technology).collect();
    for (i, r) in seek.shown().iter().map(|&i| &RECIPES[recipes[i]]).enumerate() {
        let Some((x, y)) = table.place(i, first) else { continue };
        let ready = inventory.can_craft(r, bench, known);
        let room = table.cell.0 - 52;
        p.fill(x, y, table.cell.0 - 4, RECIPE.1 - 2, 6, if ready { 0x34FFFFFF } else { 0x0CFFFFFF });
        p.image(x + 3, y + (RECIPE.1 - 2 - icons::SIZE as i32) / 2, icons::SIZE, icons.get(r.product), !ready);
        let (bright, soft) = if ready { (0xFFFFFFFF, 0xFFD0D6DA) } else { (0xFF8C969E, 0xFF7C868E) };
        // How many there are already stays in view behind a long name.
        let name = format!("{} {}", r.yield_count, t(block::name(r.product)));
        let have = match inventory.count(r.product) {
            0 => alloc::string::String::new(),
            n => format!("({})", n),
        };
        let beside = if have.is_empty() { 0 } else { crate::paint::width(&have, 11) + 5 };
        p.running(x + 43, y + 5, room - beside, 11, bright, &name, age);
        let end = crate::paint::width(&name, 11).min(room - beside);
        p.canvas.draw_text(x + 43 + end + 5, y + 5, ACCENT, 1, 11, &have);
        let mut needs = alloc::string::String::new();
        for (id, count) in r.needs {
            let gap = if needs.is_empty() { "" } else { " + " };
            needs = format!("{}{}{} {}", needs, gap, count, t(block::name(*id)));
        }
        if let Some(topic) = r.topic.filter(|_| !r.is_known(known)) {
            needs = tf("Research first: {}", &[&t(crate::research::STUDIES[topic as usize].name)]).into();
        }
        label(p, x + 43, y + 21, room, soft, &needs, age);
    }
}

/// A name in its cell: a little smaller if need be, else it runs through.
fn label(p: &Painter, x: i32, y: i32, room: i32, color: u32, name: &str, age: u32) {
    let size = if crate::paint::width(name, 10) > room && crate::paint::width(name, 9) <= room { 9 } else { 10 };
    p.running(x, y, room, size, color, name, age);
}

/// A name that stays inside of its cell: a little smaller if need be, else cut.
fn fitted(name: &str, room: i32) -> (u16, alloc::string::String) {
    let wide = |text: &str, size: u16| libanyui_client::measure_text(text, 1, size).0 as i32;
    let mut text = alloc::string::String::from(name);
    if let Some(size) = [10, 9].into_iter().find(|&size| wide(name, size) <= room) {
        return (size, text);
    }
    // "OR gate" is still clear without its second half.
    if let Some((first, _)) = name.split_once('-').filter(|(first, _)| wide(first, 10) <= room) {
        return (10, first.into());
    }
    while text.pop().is_some() {
        let cut = format!("{}…", text.trim_end_matches(['-', ' ']));
        if wide(&cut, 9) <= room {
            return (9, cut);
        }
    }
    (9, text)
}

fn draw_hotbar(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    inventory: &Inventory,
    icons: &Icons,
) {
    let p = Painter::new(canvas);
    for slot in 0..HOTBAR_SLOTS {
        let place::Place { x, y, w: slot_w, h: slot_h } = place::slot(canvas_w as i32, canvas_h as i32, slot);
        let selected = slot == inventory.selected_slot();
        p.fill(x, y, slot_w, slot_h, 8, if selected { 0xB0303840 } else { 0x80181C20 });
        if selected {
            p.frame(x - 1, y - 1, slot_w + 2, slot_h + 2, 9, 2.0, ACCENT);
        }
        if let Some(block_id) = inventory.slot_block(slot) {
            p.image(x + (slot_w - icons::SIZE as i32) / 2, y + 2, icons::SIZE, icons.get(block_id), inventory.slot_count(slot) == 0);
            let count = alloc::format!("{}", inventory.slot_count(slot));
            let at = x + slot_w - 5 - libanyui_client::measure_text(&count, 1, 11).0 as i32;
            canvas.draw_text(at + 1, y + 29, 0xC0000000, 1, 11, &count);
            canvas.draw_text(at, y + 28, 0xFFFFFFFF, 1, 11, &count);
        }
    }
}

fn draw_mining_overlay(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    mining_progress: f32,
    target_block: Option<block::Id>,
) {
    let Some(block_id) = target_block else {
        return;
    };
    if mining_progress <= 0.0 {
        return;
    }

    let cx = canvas_w as i32 / 2;
    let cy = canvas_h as i32 / 2;
    let crack_stage = ((mining_progress.clamp(0.0, 0.999) * 3.0) as u32).min(2) + 1;
    let box_size = 46i32;
    let x = cx - box_size / 2;
    let y = cy - box_size / 2;

    if crack_stage >= 1 {
        canvas.draw_line(x + 8, y + 8, x + 38, y + 36, 0xCCFFFFFF);
        canvas.draw_line(x + 18, y + 10, x + 12, y + 30, 0xCCFFFFFF);
    }
    if crack_stage >= 2 {
        canvas.draw_line(x + 30, y + 10, x + 16, y + 36, 0xCCFFFFFF);
        canvas.draw_line(x + 8, y + 24, x + 36, y + 20, 0xCCFFFFFF);
    }
    if crack_stage >= 3 {
        canvas.draw_line(x + 10, y + 38, x + 34, y + 8, 0xCCFFFFFF);
        canvas.draw_line(x + 22, y + 8, x + 24, y + 38, 0xCCFFFFFF);
    }

    // A short swing and chips of the targeted material accompany each strike.
    let phase = (mining_progress * 3.0) % 1.0;
    let swing = 1.0 - (phase * 2.0 - 1.0).abs();
    let hx = cx + 70 - (swing * 39.0) as i32;
    let hy = cy + 56 - (swing * 35.0) as i32;
    canvas.draw_thick_line(hx + 44, hy + 55, hx, hy, 0xFF70412A, 12);
    canvas.draw_thick_line(hx + 40, hy + 43, hx, hy, 0xFFC99259, 5);
    canvas.draw_thick_line(hx - 14, hy + 12, hx + 14, hy - 12, 0xFFBACDD3, 13);
    canvas.draw_thick_line(hx - 16, hy + 10, hx + 12, hy - 14, 0xFFEBF3F4, 3);
    let (r, g, b) = block::block_color(block_id, true, false);
    let dust =
        0xFF000000 | ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8 | (b * 255.0) as u32;
    for i in 0..8 {
        let t = (phase + i as f32 * 0.19) % 1.0;
        let dx = ((i * 15 - 51) as f32 * t) as i32;
        let dy = (t * (112.0 * t - 98.0)) as i32;
        canvas.fill_rect(cx + dx, cy + dy, 4, 4, dust);
    }
    let bar_w = 120i32;
    let bar_h = 8i32;
    let bar_x = cx - bar_w / 2;
    let bar_y = cy + 36;
    canvas.fill_rect(bar_x, bar_y, bar_w as u32, bar_h as u32, 0x90111418);
    canvas.fill_rect(
        bar_x,
        bar_y,
        (bar_w as f32 * mining_progress.clamp(0.0, 1.0)) as u32,
        bar_h as u32,
        0xFFD7A43C,
    );
    canvas.draw_rect(bar_x, bar_y, bar_w as u32, bar_h as u32, 0xD0FFFFFF, 1);
    canvas.draw_text(
        bar_x,
        bar_y - 16,
        0xFFFFFFFF,
        1,
        12,
        t(block::name(block_id)),
    );
}

/// Text with a soft shadow, readable on any background.
fn shaded(c: &libanyui_client::Canvas, x: i32, y: i32, text: &str) {
    c.draw_text(x + 1, y + 1, 0xA0000000, 1, 13, text);
    c.draw_text(x, y, 0xFFFFFFFF, 1, 13, text);
}

/// Names above the others, what they said, orders for the helper and blows.
pub fn draw_company(s: &crate::state::GameState) {
    use crate::math::*;
    let c = &s.canvas;
    let p = Painter::new(c);
    let (w, h) = (s.canvas_w as i32, s.canvas_h as i32);
    if s.struck > 0.0 {
        let red = ((s.struck * 110.0) as u32) << 24 | 0xC02818;
        for (x, y, w, h) in [(0, 0, w, 18), (0, h - 18, w, 18), (0, 18, 18, h - 36), (w - 18, 18, 18, h - 36)] {
            p.fill(x, y, w, h, 0, red);
        }
    }
    let (ex, ey, ez) = s.player.eye_position();
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let ahead = [sy * cp, -sp, -cy * cp];
    let right = [cy, 0.0, sy];
    let up = cross(right, ahead);
    let here = add([ex, ey, ez], s.sway.shift);
    let villagers = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Villager && length(sub(c.pos, here)) < 7.0);
    let villagers = villagers.filter_map(|c| Some((alloc::string::String::from(*crate::life::village::NAMES.get(c.master as usize & 255)?), c.pos)));
    for (name, pos) in crate::session::others(s).into_iter().map(|o| (o.name, o.pos)).chain(villagers) {
        let to = sub(add(pos, [0.0, 2.1, 0.0]), here);
        let far = dot(to, ahead);
        if !(0.5..60.0).contains(&far) {
            continue;
        }
        // Half of the picture is tan 35 degrees high.
        let unit = h as f32 * 0.5 / (0.7002 * far);
        let tw = libanyui_client::measure_text(&name, 1, 13).0;
        let x = w / 2 + (dot(to, right) * unit) as i32 - tw as i32 / 2;
        let y = h / 2 - (dot(to, up) * unit) as i32 - 18;
        p.fill(x - 6, y - 3, tw as i32 + 12, 20, 5, 0x70101418);
        c.draw_text(x, y, 0xFFFFFFFF, 1, 13, &name);
    }
    if s.backpack {
        return;
    }
    if let Some(engine) = crate::session::engine(s) {
        draw_engine(s, engine);
    }
    draw_line(s);
    deal::draw(s);
    let tale = if s.sheet.is_none() { tale::draw(s).or_else(|| tale::called(s)) } else { None };
    let tasks = s.settings.tasks && s.lessons.next().is_none() && s.diary.is_none()
        && s.campaign.as_ref().is_some_and(|c| s.sheet.is_none() || c.story.open().next().is_some());
    let (left, beside) = place::map_left(w, chart::SIZE, tasks.then(|| tale::task_left(w)));
    let task_bottom = if tasks && (s.sheet.is_none() || beside) { tale::tasks(s) } else { 0 };
    chart::draw(s, left);
    diary::draw(s);
    // Messages stand above a talk.
    let mut y = tale.map_or(h - 120, |top| (top - 6).max(120)) - s.talk.len() as i32 * 19 - prompt::tall(s);
    // Keep recent messages clear of the legend at the foot of the map.
    let (left, room) = if beside && s.sheet.is_some() {
        let start = tale::task_left(w);
        (start, w - start - 14)
    } else {
        crate::touch::messages(w)
    };
    let folded = s.talk.iter().flat_map(|(line, _)| if room > 0 { crate::paint::wrap(line, 13, room) } else { alloc::vec![line.clone()] });
    let folded: alloc::vec::Vec<_> = folded.collect();
    y -= (folded.len() - s.talk.len()) as i32 * 19;
    for line in &folded {
        if s.sheet.is_none() || !beside || y >= task_bottom + 8 {
            shaded(c, left, y, line);
        }
        y += 19;
    }
    prompt::draw(s);
    if s.orders {
        draw_orders(s);
    }
}

/// How tight the own line is while a fish hangs on it.
fn draw_line(s: &crate::state::GameState) {
    let Some(line) = s.sim.angling.line(crate::session::own(s)) else { return };
    if !matches!(line.state, crate::angling::State::Fight | crate::angling::State::Beast) {
        return;
    }
    let (x, y) = (s.canvas_w as i32 / 2 - BAR_W / 2, 40);
    Painter::new(&s.canvas).panel(x - 14, y - 22, BAR_W + 28, 42, 10, 0xB8242B32, 0xC4171C21);
    bar(&s.canvas, x, y, t("Line tension"), line.strain, if line.strain > 0.75 { 0xFFE0705A } else { ACCENT });
}

/// What a driver has to know: speed, steam, water and coal.
fn draw_engine(s: &crate::state::GameState, e: &crate::physics::train::Seen) {
    let near = |c: &&crate::physics::train::Seen| crate::math::length(crate::math::sub(c.pos, e.pos)) < 24.0;
    if s.sim.rails.seen.iter().filter(near).any(|c| c.kind == block::LAYER) {
        let rails: u32 = s.sim.rails.seen.iter().filter(near).filter(|c| c.load.0 == block::RAIL).map(|c| c.load.1 as u32).sum();
        let p = Painter::new(&s.canvas);
        p.panel(14, 212, BAR_W + 28, 30, 10, 0xB8242B32, 0xC4171C21);
        p.text(28, 219, 13, 0xFFFFFFFF, t("Rails in the train"));
        p.text_right(14 + 14 + BAR_W, 219, 13, 0xFFD8DEE2, &format!("{}", rails));
    }
    let c = &s.canvas;
    let (x, y) = (14, 40);
    let p = Painter::new(c);
    let (sin, cos) = crate::math::sin_cos(e.yaw());
    let sign = if e.speed < -0.05 { -1.0 } else { 1.0 };
    let next = s.sim.world.lines.next(e.pos.map(crate::math::floor), [sin * sign, 0.0, -cos * sign]);
    p.panel(x, y, BAR_W + 28, if next.is_some() { 164 } else { 132 }, 10, 0xB8242B32, 0xC4171C21);
    if let Some((name, left)) = next {
        c.draw_text(x + 14, y + 139, 0xFFFFFFFF, 1, 13, &name);
        let left = if left < 1000 { format!("{} m", left / 10 * 10) } else { format!("{}.{} km", left / 1000, left / 100 % 10) };
        let wide = libanyui_client::measure_text(&left, 1, 13).0 as i32;
        c.draw_text(x + 14 + BAR_W - wide, y + 139, 0xFFD8DEE2, 1, 13, &left);
    }
    let electric = e.kind == block::EXPRESS;
    c.draw_text(x + 14, y + 10, 0xFFFFFFFF, 1, 14, t(if electric { "High-speed train" } else { "Steam engine" }));
    let speed = format!("{} km/h", (e.speed.abs() * 3.6 + 0.5) as i32);
    let wide = libanyui_client::measure_text(&speed, 1, 14).0 as i32;
    c.draw_text(x + 14 + BAR_W - wide, y + 10, 0xFFFFFFFF, 1, 14, &speed);
    if electric {
        bar(c, x + 14, y + 48, t("Speed"), e.speed.abs() / crate::physics::train::EXPRESS_SPEED, 0xFFE9EDF0);
        bar(c, x + 14, y + 78, t("Power from the wire"), e.steam, 0xFF6CC8F0);
        // Why it does not go.
        let line = match (e.burns, e.steam > 0.05) {
            (false, _) => "No wire above the train",
            (_, false) => "The wire has no power",
            _ => "It brakes by itself before curves",
        };
        c.draw_text(x + 14, y + 106, 0xFFD8DEE2, 1, 12, t(line));
        return;
    }
    bar(c, x + 14, y + 48, t("Steam"), e.steam, 0xFFE9EDF0);
    bar(c, x + 14, y + 78, t("Water"), e.water, 0xFF6CC8F0);
    let coal = format!("{}: {}", t("Coal"), e.coal);
    bar(c, x + 14, y + 108, &coal, e.coal as f32 / crate::physics::train::BUNKER as f32, ACCENT);
}

fn draw_orders(s: &crate::state::GameState) {
    let c = &s.canvas;
    let now = crate::session::helper(s);
    let names = ["Follow me", "Gather", "Build a hut", "Guard", "Wait here", "Build it like me"];
    let (x, y) = (s.canvas_w as i32 - 226, s.canvas_h as i32 / 2 - 130);
    let p = Painter::new(c);
    // Only known where the world runs, not to guests.
    let known = s.sim.life.lore.helpers.get(&crate::session::own(s));
    // Fingers need more room than a line of text.
    let step = if crate::touch::on() { 34 } else { 24 };
    let below = 50 + (names.len() as i32 + 1) * step;
    p.panel(x, y, 212, below + if known.is_some() { 72 } else { 0 }, 12, 0xE0242B32, 0xE8171C21);
    c.draw_text(x + 14, y + 12, 0xFFFFFFFF, 1, 15, t("Helper"));
    for (i, name) in names.iter().chain(&["Come here"]).enumerate() {
        let line = y + 42 + i as i32 * step;
        crate::touch::row(i, [x, line - (step - 16) / 2, 212, step]);
        if now == crate::life::Order::from_u8(i as u8) {
            p.fill(x + 8, line - 4, 196, 22, 6, 0x40FFFFFF);
        }
        c.draw_text(x + 16, line, 0xFFD8DEE2, 1, 13, &format!("{}", i + 1));
        c.draw_text(x + 38, line, 0xFFFFFFFF, 1, 13, t(name));
    }
    let Some(known) = known else { return };
    for (i, skill) in crate::life::learn::skill::Skill::ALL.into_iter().enumerate() {
        let line = y + below + i as i32 * 22;
        c.draw_text(x + 16, line, 0xFFD8DEE2, 1, 12, t(skill.name()));
        for n in 0..5 {
            let color = if n < known.skills.level(skill) as i32 { ACCENT } else { 0x38FFFFFF };
            p.fill(x + 122 + n * 15, line + 3, 11, 8, 3, color);
        }
    }
}
