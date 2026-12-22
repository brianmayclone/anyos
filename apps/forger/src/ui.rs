use anyos_std::i18n::{t, tf};
use alloc::format;
use alloc::string::String;

use crate::block;
use crate::inventory::{Inventory, HOTBAR_SLOTS};

/// Format stats into a window title string.
pub fn format_title(fps: u32, x: f32, y: f32, z: f32, block_name: &str, fog_chunks: f32) -> String {
    format!(
        "Forger | FPS: {} | Pos: {:.1}, {:.1}, {:.1} | Block: {} | View: {:.0} chunks",
        fps, x, y, z, block_name, fog_chunks
    )
}

pub fn draw_hud(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    inventory: &Inventory,
    mining_progress: f32,
    target_block: Option<u8>,
    backpack: bool,
    vitals: &crate::survival::Vitals,
    captured: bool,
    rescued: bool,
) {
    let cx = canvas_w as i32 / 2;
    let cy = canvas_h as i32 / 2;
    canvas.fill_rect(4, 4, canvas_w.saturating_sub(8), 28, 0xCC0D1924);
    if vitals.survival {
        canvas.fill_rect(12, 40, 164, 22, 0xDD12212D);
        canvas.draw_text(20, 44, 0xFFFFEEE4, 1, 12, "Leben");
        canvas.fill_rect(68, 47, 100, 8, 0xFF3C343A);
        canvas.fill_rect(68, 47, vitals.health as u32, 8, 0xFFEF815B);
        if vitals.air < crate::survival::MAX_AIR {
            canvas.fill_rect(12, 65, 164, 22, 0xDD12212D);
            canvas.draw_text(20, 69, 0xFFD4F7FF, 1, 12, "Luft");
            canvas.fill_rect(68, 72, 100, 8, 0xFF293C52);
            canvas.fill_rect(
                68,
                72,
                (vitals.air * 100.0 / crate::survival::MAX_AIR) as u32,
                8,
                0xFF52DAFF,
            );
        }
    }
    draw_hotbar(canvas, canvas_w, canvas_h, inventory);
    if backpack {
        draw_backpack(canvas, canvas_w, canvas_h, inventory);
    } else {
        draw_crosshair(canvas, canvas_w, canvas_h);
        draw_mining_overlay(canvas, canvas_w, canvas_h, mining_progress, target_block);
        if rescued || !captured {
            let text = if rescued {
                t("Rescued to the starting point")
            } else {
                t("Click   Look around     E   Inventory     Esc   Menu")
            };
            canvas.fill_rect(cx - 157, cy + 54, 314, 26, 0xE2152430);
            canvas.draw_text(cx - 143, cy + 60, 0xFFEDF6E8, 1, 12, text);
        }
    }
}

/// Isometric material chips use the game's own palette.
fn chip(c: &libanyui_client::Canvas, x: i32, y: i32, id: u8) {
    let tint = |top, k: f32| {
        let (r, g, b) = block::block_color(id, top, false);
        let v = |p: f32| (p * k * 255.0).min(255.0) as u32;
        0xFF000000 | (v(r) << 16) | (v(g) << 8) | v(b)
    };
    let (a, b, top) = (tint(false, 1.05), tint(false, 0.68), tint(true, 1.3));
    for dx in 0..10 {
        let dy = dx / 2;
        c.draw_line(x - dx - 1, y + 4 - dy, x - dx - 1, y + 13 - dy, a);
        c.draw_line(x + dx, y + 4 - dy, x + dx, y + 13 - dy, b);
        c.draw_line(x - dx - 1, y - 5 + dy, x - dx - 1, y + 4 - dy, top);
        c.draw_line(x + dx, y - 5 + dy, x + dx, y + 4 - dy, top);
    }
}

fn bag_origin(w: u32, h: u32) -> (i32, i32) {
    (w as i32 / 2 - 234, h as i32 / 2 - 191)
}
pub fn inventory_click(inventory: &mut Inventory, w: u32, h: u32, x: i32, y: i32) {
    let (ox, oy) = bag_origin(w, h);
    let (dx, dy) = (x - ox - 18, y - oy - 64);
    if (0..432).contains(&dx) && (0..180).contains(&dy) && dx % 72 < 68 && dy % 60 < 56 {
        let i = (dy / 60 * 6 + dx / 72) as usize;
        inventory.bind(crate::inventory::MATERIALS[i]);
    }
    let dy = dy - 208;
    if (0..432).contains(&dx) && (0..60).contains(&dy) && dx % 216 < 212 && dy % 30 < 27 {
        inventory.craft((dy / 30 * 2 + dx / 216) as usize);
    }
}

fn draw_backpack(c: &libanyui_client::Canvas, w: u32, h: u32, inventory: &Inventory) {
    let (ox, oy) = bag_origin(w, h);
    c.fill_rect(ox, oy, 468, 348, 0xFF0F1E29);
    c.draw_rect(ox, oy, 468, 348, 0xFF5C7D85, 1);
    c.fill_rect(ox + 18, oy + 14, 4, 20, 0xFFF9C46A);
    c.draw_text(ox + 29, oy + 14, 0xFFFFF1D9, 1, 18, t("Supplies"));
    c.draw_text(ox + 338, oy + 17, 0xFF9DC5C6, 1, 12, t("E   Close"));
    c.draw_text(
        ox + 18,
        oy + 41,
        0xFFB4CFD4,
        1,
        12,
        &tf(
            "1–9   Choose a slot     Click   Put material on slot {}",
            &[&format!("{}", inventory.selected_slot() + 1)],
        ),
    );
    for (i, &id) in crate::inventory::MATERIALS.iter().enumerate() {
        let x = ox + 18 + (i % 6) as i32 * 72;
        let y = oy + 64 + (i / 6) as i32 * 60;
        let n = inventory.count(id);
        c.fill_rect(x, y, 68, 56, if n > 0 { 0xFF284652 } else { 0xFF192C3A });
        if inventory.selected_block() == Some(id) {
            c.draw_rect(x, y, 68, 56, 0xFFF9C46A, 2);
        }
        chip(c, x + 18, y + 15, id);
        c.draw_text(x + 33, y + 11, 0xFFFDE9B9, 1, 11, &format!("{}", n));
        c.draw_text(
            x + 5,
            y + 35,
            if n > 0 { 0xFFFFFFFF } else { 0xFFA1B3BC },
            1,
            10,
            t(block::BLOCK_NAMES[id as usize]),
        );
    }
    c.draw_text(ox + 18, oy + 249, 0xFFFFE6B3, 1, 13, t("Crafting"));
    for (i, r) in crate::inventory::RECIPES.iter().enumerate() {
        let x = ox + 18 + (i % 2) as i32 * 216;
        let y = oy + 272 + (i / 2) as i32 * 30;
        let available = inventory.count(r.ingredient) >= r.cost;
        c.fill_rect(
            x,
            y,
            212,
            27,
            if available { 0xFF326C59 } else { 0xFF1E3441 },
        );
        c.draw_text(
            x + 8,
            y + 6,
            if available { 0xFFFFFFFF } else { 0xFF93A9B6 },
            1,
            12,
            &format!(
                "{} {}   →   {} {}",
                r.cost,
                t(block::BLOCK_NAMES[r.ingredient as usize]),
                r.yield_count,
                t(block::BLOCK_NAMES[r.product as usize])
            ),
        );
    }
}

fn draw_crosshair(canvas: &libanyui_client::Canvas, canvas_w: u32, canvas_h: u32) {
    let cx = canvas_w as i32 / 2;
    let cy = canvas_h as i32 / 2;
    canvas.draw_line(cx - 8, cy, cx - 2, cy, 0xE6FFFFFF);
    canvas.draw_line(cx + 2, cy, cx + 8, cy, 0xE6FFFFFF);
    canvas.draw_line(cx, cy - 8, cx, cy - 2, 0xE6FFFFFF);
    canvas.draw_line(cx, cy + 2, cx, cy + 8, 0xE6FFFFFF);
    canvas.draw_rect(cx - 1, cy - 1, 3, 3, 0xAA000000, 1);
}

fn draw_hotbar(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    inventory: &Inventory,
) {
    let slot_w = 56i32;
    let slot_h = 40i32;
    let gap = 6i32;
    let total_w = HOTBAR_SLOTS as i32 * slot_w + (HOTBAR_SLOTS as i32 - 1) * gap;
    let start_x = (canvas_w as i32 - total_w) / 2;
    let y = canvas_h as i32 - slot_h - 18;

    canvas.fill_rect(
        start_x - 10,
        y - 10,
        (total_w + 20) as u32,
        (slot_h + 20) as u32,
        0x7A11151B,
    );
    canvas.draw_rect(
        start_x - 10,
        y - 10,
        (total_w + 20) as u32,
        (slot_h + 20) as u32,
        0xCC8CA0B3,
        1,
    );

    for slot in 0..HOTBAR_SLOTS {
        let x = start_x + slot as i32 * (slot_w + gap);
        let selected = slot == inventory.selected_slot();
        let fill = if selected { 0xDD2B333D } else { 0xB01B2027 };
        let border = if selected { 0xFFF2C94C } else { 0xCC657280 };
        canvas.fill_rect(x, y, slot_w as u32, slot_h as u32, fill);
        canvas.draw_rect(
            x,
            y,
            slot_w as u32,
            slot_h as u32,
            border,
            if selected { 2 } else { 1 },
        );
        let label = alloc::format!("{}", slot + 1);
        canvas.draw_text(x + 4, y + 4, 0xA0FFFFFF, 4, 10, &label);

        if let Some(block_id) = inventory.slot_block(slot) {
            chip(canvas, x + slot_w / 2, y + 13, block_id);
            let count = alloc::format!("{}", inventory.slot_count(slot));
            canvas.draw_text(
                x + slot_w - 5 - count.len() as i32 * 7,
                y + 25,
                0xFFD9E3EA,
                1,
                11,
                &count,
            );
        }
    }
}

fn draw_mining_overlay(
    canvas: &libanyui_client::Canvas,
    canvas_w: u32,
    canvas_h: u32,
    mining_progress: f32,
    target_block: Option<u8>,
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
        t(block::BLOCK_NAMES[block_id as usize]),
    );
}
