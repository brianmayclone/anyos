// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]

use anyos_std::i18n;
use anyos_std::String;
use anyos_std::Vec;
use anyui::Widget;
use libanyui_client as anyui;

mod grid;

anyos_std::entry!(main);

// ── Constants ────────────────────────────────────────────────────────────────

const ICO_PAK_PATH: &str = "/System/media/ico.pak";

// ── Data model ───────────────────────────────────────────────────────────────

struct UniqueIcon {
    name: String,
    has_filled: bool,
    has_outline: bool,
}

struct AppState {
    win: anyui::Window,
    status_label: anyui::Label,
    grid: grid::Grid,

    all_icons: Vec<UniqueIcon>,
    /// Places in `all_icons` that fit the search, the best first
    matches: Vec<usize>,

    current_color: u32,
    icon_mode: u32, // 0=filled, 1=outline, 2=both
    search_query: String,
    selected_icon_name: String,
}

anyos_std::global_app_state!(AppState);

// ── ico.pak binary parser ────────────────────────────────────────────────────

fn u16_le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn parse_icon_names(pak: &[u8]) -> Vec<UniqueIcon> {
    let mut icons: Vec<UniqueIcon> = Vec::new();
    if pak.len() < 20 || &pak[0..4] != b"IPAK" {
        return icons;
    }
    let version = u16_le(&pak[4..6]);
    if version != 3 {
        return icons;
    }

    let filled_count = u16_le(&pak[6..8]) as usize;
    let outline_count = u16_le(&pak[8..10]) as usize;
    let names_offset = u32_le(&pak[12..16]) as usize;
    let total = filled_count + outline_count;

    let index_base = 20usize;
    let entry_size = 16usize;

    // Pre-allocate to avoid repeated Vec growth
    icons.reserve(total);

    for i in 0..total {
        let off = index_base + i * entry_size;
        if off + entry_size > pak.len() {
            break;
        }

        let name_off = u32_le(&pak[off..off + 4]) as usize;
        let name_len = u16_le(&pak[off + 4..off + 6]) as usize;
        // Position decides the style: filled entries come first.
        let filled = i < filled_count;

        let abs_name = names_offset + name_off;
        if abs_name + name_len > pak.len() {
            continue;
        }

        if let Ok(name_str) = core::str::from_utf8(&pak[abs_name..abs_name + name_len]) {
            icons.push(UniqueIcon {
                name: String::from(name_str),
                has_filled: filled,
                has_outline: !filled,
            });
        }

        // Yield every 500 entries to avoid starving other tasks
        if i > 0 && i % 500 == 0 {
            anyos_std::process::yield_cpu();
        }
    }

    icons.sort_by(|a, b| a.name.cmp(&b.name));
    // One cell per name, no matter how many styles it has.
    icons.dedup_by(|next, kept| {
        let same = next.name == kept.name;
        if same {
            kept.has_filled |= next.has_filled;
            kept.has_outline |= next.has_outline;
        }
        same
    });
    icons
}

// ── Fuzzy search ─────────────────────────────────────────────────────────────

fn fuzzy_score(query: &str, target: &str) -> u32 {
    if query.is_empty() {
        return 1;
    }

    let q = query.as_bytes();
    let t = target.as_bytes();

    let mut qi = 0usize;
    let mut score = 0u32;
    let mut prev_match: i32 = -1;
    let mut first_match: i32 = -1;

    for (ti, &tb) in t.iter().enumerate() {
        if qi < q.len() && tb.to_ascii_lowercase() == q[qi].to_ascii_lowercase() {
            if first_match == -1 {
                first_match = ti as i32;
            }
            if prev_match >= 0 && ti as i32 == prev_match + 1 {
                score += 10;
            }
            if ti == 0 || t[ti - 1] == b'-' {
                score += 15;
            }
            score += 5;
            prev_match = ti as i32;
            qi += 1;
        }
    }

    if qi < q.len() {
        return 0;
    }

    if first_match == 0 {
        score += 20;
    }
    if q.len() == t.len() {
        score += 50;
    }
    let spread = (prev_match - first_match + 1) as u32;
    if spread > q.len() as u32 {
        score = score.saturating_sub((spread - q.len() as u32) * 2);
    }

    score.max(1)
}

// ── Cell click callback ──────────────────────────────────────────────────────

extern "C" fn on_cell_clicked(_id: u32, _event_type: u32, userdata: u64) {
    select_cell(userdata as usize);
}

fn select_cell(cell: usize) {
    let s = app();
    let Some(entry) = s.grid.select(cell) else { return };
    let Some(&icon) = s.matches.get(entry) else { return };
    s.selected_icon_name = s.all_icons[icon].name.clone();
    s.status_label.set_text(&anyos_std::format!("{}  ·  {}", s.selected_icon_name, count_text(s)));
}

fn count_text(s: &AppState) -> String {
    if s.matches.len() == s.all_icons.len() {
        anyos_std::format!("{} {}", s.matches.len(), i18n::t("icons"))
    } else {
        anyos_std::format!("{} / {} {}", s.matches.len(), s.all_icons.len(), i18n::t("icons"))
    }
}

// ── Filtering logic ──────────────────────────────────────────────────────────

fn filter_icons(s: &AppState) -> Vec<(usize, u32)> {
    let mut matches: Vec<(usize, u32)> = Vec::new();

    for (i, icon) in s.all_icons.iter().enumerate() {
        let type_ok = match s.icon_mode {
            0 => icon.has_filled,
            1 => icon.has_outline,
            _ => true,
        };
        if !type_ok {
            continue;
        }

        let score = fuzzy_score(s.search_query.as_str(), icon.name.as_str());
        if score > 0 {
            matches.push((i, score));
        }
    }

    matches.sort_by(|a, b| b.1.cmp(&a.1));
    matches
}

// ── Display refresh ──────────────────────────────────────────────────────────

/// Shows what fits the search and the chosen style.
fn refresh_display() {
    let s = app();
    s.matches = filter_icons(s).into_iter().map(|(icon, _)| icon).collect();
    s.selected_icon_name.clear();
    s.status_label.set_text(&count_text(s));
    s.grid.show(s.matches.len());
    draw_rows();
}

/// Draws the rows in view.
fn draw_rows() {
    let s = app();
    let (width, height) = s.win.get_size();
    let size = (width, height.saturating_sub(anyui::bars::TOOLBAR_H + anyui::bars::STATUS_H));
    let (icons, matches, mode, color) = (&s.all_icons, &s.matches, s.icon_mode, s.current_color);
    s.grid.update(
        size,
        |entry| icons[matches[entry]].name.clone(),
        |entry, size| {
            let icon = &icons[matches[entry]];
            let filled = mode == 0 || (mode != 1 && icon.has_filled);
            let style = if filled { anyui::IconType::Filled } else { anyui::IconType::Outline };
            anyui::Icon::system(&icon.name, style, color, size)
        },
    );
}

// ── Main ─────────────────────────────────────────────────────────────────────

fn main() {
    if !anyui::init() {
        return;
    }
    i18n::init();

    // Parse ico.pak to enumerate all icon names (pure CPU work, no IPC)
    let all_icons = match anyos_std::fs::read_to_vec(ICO_PAK_PATH) {
        Ok(pak_data) => parse_icon_names(&pak_data),
        Err(_) => {
            anyos_std::println!("[iconview] Failed to read ico.pak");
            Vec::new()
        }
    };

    // Build minimal UI shell (only ~10 widget creations)
    let win = anyui::Window::new(i18n::t("Icon Browser"), -1, -1, 900, 600);
    win.set_min_size(500, 320);

    let toolbar = anyui::bars::toolbar(&win);
    let search = anyui::SearchField::new();
    search.set_size(240, 30);
    search.set_placeholder(i18n::t("Search icons..."));
    toolbar.add(&search);

    toolbar.add_separator();

    let seg_str = anyos_std::format!(
        "{}|{}|{}",
        i18n::t("Filled"),
        i18n::t("Outline"),
        i18n::t("Both")
    );
    let seg = anyui::SegmentedControl::new(&seg_str);
    seg.set_size(260, 30);
    seg.set_state(2);
    toolbar.add(&seg);

    toolbar.add_separator();

    let color_label = toolbar.add_label(i18n::t("Color:"));
    color_label.set_size(56, 30);
    color_label.set_text_align(anyui::TEXT_ALIGN_CENTER);

    let color_well = anyui::ColorWell::new();
    color_well.set_size(28, 28);
    color_well.set_selected_color(anyui::theme::colors().text);
    toolbar.add(&color_well);

    toolbar.add_separator();

    let btn_copy = toolbar.add_tool("copy", i18n::t("Copy Name"));

    // ── Menu bar ──
    let mut mb = anyui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("Quit"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = anyui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        1 => anyui::quit(),
        _ => {}
    });

    let status_bar = anyui::bars::status_bar(&win);
    let status_label = anyui::bars::status_text(&status_bar, anyui::DOCK_FILL, 600, anyui::TEXT_ALIGN_LEFT);
    status_label.set_text(i18n::t("Loading..."));

    let grid = grid::Grid::new(&win, draw_rows, on_cell_clicked);

    unsafe {
        APP = Some(AppState {
            win: win.clone(),
            status_label,
            grid,
            all_icons,
            matches: Vec::new(),
            current_color: anyui::theme::colors().text,
            icon_mode: 2,
            search_query: String::new(),
            selected_icon_name: String::new(),
        });
    }
    refresh_display();
    win.on_resize(|_| draw_rows());

    // Register callbacks
    search.on_text_changed(|e| {
        let text = e.text();
        app().search_query = String::from(text.as_str());
        refresh_display();
    });

    seg.on_active_changed(|e| {
        app().icon_mode = e.index;
        refresh_display();
    });

    let well = color_well.clone();
    color_well.on_color_selected(move |_| {
        let well = well.clone();
        let current = anyos_std::format!("#{:08X}", app().current_color);
        anyui::ColorPickerDialog::show(&current, move |value| {
            let Ok(color) = u32::from_str_radix(value.trim_start_matches('#'), 16) else {
                return false;
            };
            app().current_color = color;
            well.set_selected_color(color);
            refresh_display();
            true
        });
    });

    btn_copy.on_click(|_| {
        let name = app().selected_icon_name.clone();
        if !name.is_empty() {
            anyui::clipboard_set(name.as_str());
            app()
                .status_label
                .set_text(&anyos_std::format!("{}: {}", i18n::t("Copied"), name));
        }
    });

    win.on_close(|_| {
        anyui::quit();
    });

    anyui::run();
}
