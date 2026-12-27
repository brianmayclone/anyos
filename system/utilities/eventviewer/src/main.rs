//! Event Viewer — Windows EventViewer-style log viewer for anyOS.
//!
//! Reads log files produced by logd (/System/logs/system.log and rotated files)
//! and presents them in a sortable, filterable DataGrid with a detail pane.

#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n;
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

// ── Constants ────────────────────────────────────────────────────────────────

const LOG_DIR: &str = "/System/logs";
const WIN_W: u32 = 800;
const WIN_H: u32 = 520;
const TOOLBAR_H: u32 = ui::bars::TOOLBAR_H;
const DETAIL_H: u32 = 100;

// ── Parsed log entry ─────────────────────────────────────────────────────────

struct LogEntry {
    timestamp: String,
    level: String,
    source: String,
    message: String,
}

// ── Application state ────────────────────────────────────────────────────────

struct App {
    /// All parsed log entries (newest first).
    entries: Vec<LogEntry>,
    /// Filtered view indices into `entries`.
    filtered: Vec<usize>,
    /// Current level filter: 0=All, 1=Error, 2=Warn, 3=Info, 4=Kern, 5=Debug.
    filter_level: u32,
    /// Current search text (lowercase).
    search_text: String,
    /// DataGrid control.
    grid: ui::DataGrid,
    /// Detail label.
    detail: ui::Label,
    /// Status bar label.
    status: ui::Label,
}

anyos_std::global_app_state!(App);

// ── Log file parsing ─────────────────────────────────────────────────────────

/// Parse a single log line.
/// Format: `[YYYY-MM-DD HH:MM:SS] LEVEL source: message`
fn parse_log_line(line: &str) -> Option<LogEntry> {
    let line = line.trim();
    if line.len() < 22 || !line.starts_with('[') {
        return None;
    }

    // The time "[YYYY-MM-DD HH:MM:SS]", written for people with the seconds.
    let close = line.find(']')?;
    let stored = &line[1..close];
    let timestamp = format!("{}{}", i18n::stored_time(stored), stored.get(16..19).unwrap_or(""));

    let rest = line[close + 1..].trim_start();
    if rest.is_empty() {
        return None;
    }

    // Extract level (first whitespace-delimited word)
    let level_end = rest.find(' ').unwrap_or(rest.len());
    let level = String::from(&rest[..level_end]);

    let rest = rest[level_end..].trim_start();

    // Extract source and message: `source: message`
    let (source, message) = if let Some(colon_pos) = rest.find(": ") {
        (
            String::from(&rest[..colon_pos]),
            String::from(&rest[colon_pos + 2..]),
        )
    } else {
        (String::from(""), String::from(rest))
    };

    Some(LogEntry {
        timestamp,
        level,
        source,
        message,
    })
}

/// Read and parse all log files (system.log, system.log.1, etc.).
/// Returns entries with newest first.
fn load_log_files() -> Vec<LogEntry> {
    let mut entries = Vec::new();

    // Read current log file first (has newest entries)
    load_single_file(&format!("{}/system.log", LOG_DIR), &mut entries);

    // Read rotated files (older entries)
    for i in 1..=8 {
        let path = format!("{}/system.log.{}", LOG_DIR, i);
        let before = entries.len();
        load_single_file(&path, &mut entries);
        if entries.len() == before {
            break; // No more rotated files
        }
    }

    // Reverse so newest entries are first
    entries.reverse();
    entries
}

/// Parse a single log file and append entries to the vector.
fn load_single_file(path: &str, entries: &mut Vec<LogEntry>) {
    if let Ok(content) = anyos_std::fs::read_to_string(path) {
        for line in content.split('\n') {
            if let Some(entry) = parse_log_line(line) {
                entries.push(entry);
            }
        }
    }
}

// ── Filtering ────────────────────────────────────────────────────────────────

/// Level name for filter index.
fn level_matches(entry_level: &str, filter: u32) -> bool {
    match filter {
        0 => true, // All
        1 => entry_level == "ERROR",
        2 => entry_level == "WARN",
        3 => entry_level == "INFO",
        4 => entry_level == "KERN",
        5 => entry_level == "DEBUG",
        _ => true,
    }
}

/// Apply current filters and rebuild the filtered index list.
fn apply_filters(a: &mut App) {
    a.filtered.clear();
    for (i, entry) in a.entries.iter().enumerate() {
        if !level_matches(&entry.level, a.filter_level) {
            continue;
        }
        if !a.search_text.is_empty() {
            // Simple case-insensitive substring search
            let haystack_src = to_lower(&entry.source);
            let haystack_msg = to_lower(&entry.message);
            let haystack_lvl = to_lower(&entry.level);
            if !haystack_src.contains(a.search_text.as_str())
                && !haystack_msg.contains(a.search_text.as_str())
                && !haystack_lvl.contains(a.search_text.as_str())
            {
                continue;
            }
        }
        a.filtered.push(i);
    }
}

/// Simple ASCII lowercase conversion.
fn to_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b >= b'A' && b <= b'Z' {
            out.push((b + 32) as char);
        } else {
            out.push(b as char);
        }
    }
    out
}

// ── DataGrid population ─────────────────────────────────────────────────────

/// Only entries that need attention have a symbol.
fn level_mark(level: &str) -> ui::Mark {
    match level {
        "ERROR" => ui::Mark::Error,
        "WARN" => ui::Mark::Warning,
        _ => ui::Mark::None,
    }
}

/// Populate the DataGrid from the filtered entries.
fn populate_grid(a: &App) {
    let count = a.filtered.len();

    // Build row data
    let mut rows: Vec<Vec<&str>> = Vec::with_capacity(count);
    for &idx in &a.filtered {
        let e = &a.entries[idx];
        rows.push(alloc::vec![
            e.timestamp.as_str(),
            e.level.as_str(),
            e.source.as_str(),
            e.message.as_str(),
        ]);
    }
    a.grid.set_data(&rows);

    let secondary = ui::theme::colors().text_secondary;
    let mut colors = Vec::with_capacity(count * 4);
    let mut marks = Vec::with_capacity(count * 4);
    for &idx in &a.filtered {
        let mark = level_mark(&a.entries[idx].level);
        // The level column
        colors.extend([0, if mark == ui::Mark::None { secondary } else { 0 }, 0, 0]);
        marks.extend([ui::Mark::None, mark, ui::Mark::None, ui::Mark::None]);
    }
    a.grid.set_cell_colors(&colors);
    a.grid.set_cell_marks(&marks);

    // Update status bar
    let total = a.entries.len();
    let shown = a.filtered.len();
    if a.filter_level == 0 && a.search_text.is_empty() {
        a.status
            .set_text(&format!("{} {}", total, i18n::t(if total == 1 { "event" } else { "events" })));
    } else {
        a.status.set_text(&format!(
            "{} {} {} {}",
            shown,
            i18n::t("of"),
            total,
            i18n::t("events")
        ));
    }
}

/// Show detail for a selected row.
fn show_detail(a: &App, row_index: u32) {
    if (row_index as usize) >= a.filtered.len() {
        a.detail.set_text("");
        return;
    }
    let idx = a.filtered[row_index as usize];
    let e = &a.entries[idx];
    let detail = format!("{} {} {}: {}", e.timestamp, e.level, e.source, e.message);
    a.detail.set_text(&detail);
}

// ── Reload ───────────────────────────────────────────────────────────────────

/// Reload log files and refresh the view.
fn reload() {
    let a = app();
    a.entries = load_log_files();
    apply_filters(a);
    populate_grid(a);
    a.detail.set_text("");
}

// ── Main ─────────────────────────────────────────────────────────────────────

fn main() {
    if !ui::init() {
        anyos_std::println!("eventviewer: failed to load libanyui.so");
        return;
    }
    i18n::init();

    // ── Window ──
    let win = ui::Window::new(i18n::t("Event Viewer"), -1, -1, WIN_W, WIN_H);
    win.set_min_size(640, 360);

    // ── Toolbar ──
    let toolbar = ui::bars::toolbar(&win);
    let btn_refresh = toolbar.add_tool("refresh", i18n::t("Refresh"));

    toolbar.add_separator();

    let seg_items = format!(
        "{}|{}|{}|{}|{}|{}",
        i18n::t("All"),
        i18n::t("Errors"),
        i18n::t("Warnings"),
        i18n::t("Info"),
        i18n::t("Kernel"),
        i18n::t("Debug")
    );
    let seg_level = ui::SegmentedControl::new(&seg_items);
    seg_level.set_size(470, 30);
    toolbar.add(&seg_level);

    toolbar.add_separator();

    let search = ui::SearchField::new();
    search.set_placeholder(i18n::t("Search..."));
    search.set_size(140, 30);
    toolbar.add(&search);

    // ── Theme colors ──
    let tc = ui::theme::colors();

    // ── Status bar (bottom) ──
    let status_bar = ui::bars::status_bar(&win);
    let status_label = ui::bars::status_text(&status_bar, ui::DOCK_FILL, 600, ui::TEXT_ALIGN_LEFT);
    status_label.set_text(i18n::t("Loading..."));

    // ── Detail pane (above status bar) ──
    let detail_view = ui::View::new();
    detail_view.set_dock(ui::DOCK_BOTTOM);
    detail_view.set_size(WIN_W, DETAIL_H);
    detail_view.set_color(tc.editor_bg);
    detail_view.set_padding(12, 8, 12, 8);
    win.add(&detail_view);

    let detail_title = ui::Label::new(i18n::t("Details"));
    detail_title.set_position(12, 8);
    detail_title.set_size(100, 16);
    detail_title.set_text_color(tc.text_secondary);
    detail_title.set_font_size(11);
    detail_view.add(&detail_title);

    let detail_label = ui::Label::new("");
    detail_label.set_position(12, 30);
    detail_label.set_size(WIN_W - 24, DETAIL_H - 40);
    detail_label.set_text_color(tc.text);
    detail_label.set_font_size(12);
    detail_label.set_font(4); // Monospace
    detail_view.add(&detail_label);

    // ── Separator between grid and detail ──
    let sep = ui::Divider::new();
    sep.set_dock(ui::DOCK_BOTTOM);
    sep.set_size(WIN_W, 1);
    win.add(&sep);

    // ── DataGrid (fills remaining space) ──
    let grid = ui::DataGrid::new(WIN_W, WIN_H - TOOLBAR_H - DETAIL_H - 28 - 1);
    grid.set_empty_text(i18n::t("No events"));
    grid.set_dock(ui::DOCK_FILL);
    grid.set_row_height(20);
    grid.set_header_height(24);
    grid.set_font_size(12);
    grid.set_font(4); // Monospace for log data

    let cols = alloc::vec![
        ui::ColumnDef::new(i18n::t("Time")).width(170),
        ui::ColumnDef::new(i18n::t("Level")).width(92),
        ui::ColumnDef::new(i18n::t("Source")).width(100),
        ui::ColumnDef::new(i18n::t("Message")).width(450),
    ];
    grid.set_columns(&cols);
    win.add(&grid);
    // The messages take what the other columns leave.
    let messages = grid.clone();
    win.on_resize(move |e| {
        let width = ui::Control::from_id(e.id).get_size().0;
        messages.set_column_width(3, width.saturating_sub(170 + 92 + 100 + 14).max(450));
    });

    // ── Initialize app state ──
    let entries = load_log_files();
    let entry_count = entries.len();
    let mut filtered = Vec::with_capacity(entry_count);
    for i in 0..entry_count {
        filtered.push(i);
    }

    unsafe {
        APP = Some(App {
            entries,
            filtered,
            filter_level: 0,
            search_text: String::new(),
            grid,
            detail: detail_label,
            status: status_label,
        });
    }

    // Initial grid population
    populate_grid(app());

    // ── Event handlers ──

    // Refresh button
    btn_refresh.on_click(|_| {
        reload();
    });

    // Level filter
    seg_level.on_active_changed(|e| {
        let a = app();
        a.filter_level = e.index;
        apply_filters(a);
        populate_grid(a);
        a.detail.set_text("");
    });

    // Search field — filter on each keystroke
    search.on_text_changed(|e| {
        let text = e.text();
        let a = app();
        a.search_text = to_lower(&text);
        apply_filters(a);
        populate_grid(a);
        a.detail.set_text("");
    });

    // Grid row selection
    app().grid.on_selection_changed(|e| {
        show_detail(app(), e.index);
    });

    // ── Menu bar ──
    let mut mb = ui::MenuBarBuilder::new()
        .menu(i18n::t("File"))
        .item(1, i18n::t("Refresh"), 0)
        .separator()
        .item(2, i18n::t("Quit"), 0)
        .end_menu()
        .menu(i18n::t("View"))
        .item(10, i18n::t("All"), 0)
        .item(11, i18n::t("Errors"), 0)
        .item(12, i18n::t("Warnings"), 0)
        .item(13, i18n::t("Info"), 0)
        .item(14, i18n::t("Kernel"), 0)
        .item(15, i18n::t("Debug"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui::MenuBar::set(win.id(), menu_data);
    menu.on_item(move |e| match e.item_id {
        1 => reload(),
        2 => ui::quit(),
        10 => {
            seg_level.set_state(0);
            let a = app();
            a.filter_level = 0;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        11 => {
            seg_level.set_state(1);
            let a = app();
            a.filter_level = 1;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        12 => {
            seg_level.set_state(2);
            let a = app();
            a.filter_level = 2;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        13 => {
            seg_level.set_state(3);
            let a = app();
            a.filter_level = 3;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        14 => {
            seg_level.set_state(4);
            let a = app();
            a.filter_level = 4;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        15 => {
            seg_level.set_state(5);
            let a = app();
            a.filter_level = 5;
            apply_filters(a);
            populate_grid(a);
            a.detail.set_text("");
        }
        _ => {}
    });

    // Auto-refresh every 10 seconds
    ui::set_timer(10_000, || {
        reload();
    });

    // ── Run ──
    ui::run();
}
