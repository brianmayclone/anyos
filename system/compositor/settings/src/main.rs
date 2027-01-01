#![no_std]
#![no_main]

use alloc::string::String;
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::Widget;

mod change;
mod directory;
mod domain;
mod locator;
mod gpo;
mod graphics_driver;
mod graphics_seen;
mod introduction;
mod keep_focus;
mod sysvol;
mod layout;
mod look;
mod module_loader;
mod page_apps;
mod page_dashboard;
mod page_devices;
mod page_display;
mod page_display_multimon;
mod page_dock;
mod page_file_types;
mod page_general;
mod page_keyboard;
mod page_mouse;
mod page_bluetooth;
mod page_certificates;
mod page_network;
mod page_power;
mod page_profile;
mod page_rdp;
mod page_sound;
mod page_update;
mod single_window;
use librdp_config as rdp_config;
mod types;
mod zone_map;
mod zone_picker;

use libdevices::{icons, model};
use types::*;

anyos_std::entry!(main);

// ── Global state ────────────────────────────────────────────────────────────

struct AppState {
    pages: Vec<PageEntry>,
    sidebar_ids: Vec<u32>,
    sidebar_label_ids: Vec<u32>,
    group_ids: Vec<(u32, &'static str)>,
    sidebar_id: u32,
    sidebar_header_id: u32,
    search: ui::SearchField,
    empty_id: u32,
    compact: bool,
    /// Display scale for which the symbols were drawn
    scale: u32,
    active_idx: usize,
    content_scroll: ui::ScrollView,
    sidebar_scroll_id: u32,
    sidebar_panel_id: u32,
    win_id: u32,
    title_label_id: u32,
    bluetooth_watch: Option<page_bluetooth::Watch>,
    media_watch: Option<page_devices::MediaWatch>,
    mixer_watch: Option<page_sound::MixerWatch>,
    network_watch: Option<page_network::Watch>,
    /// A certificate that Finder opened, until its page shows it.
    certificate: Option<alloc::string::String>,
    rdp_watch: Option<page_rdp::FingerprintWatch>,
}

anyos_std::global_app_state!(AppState);

// ── Main ────────────────────────────────────────────────────────────────────

fn main() {
    if !ui::init() {
        return;
    }
    // Pictures of devices. Without it they stay empty.
    anyos_std::i18n::init();
    let t = anyos_std::i18n::t;

    let pages = module_loader::builtin_pages();
    // Sessionhost sends the bundle arguments without argv[0]. A command
    // line launched by the shell includes the program path.
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let len = anyos_std::process::getargs(&mut args);
    let command = core::str::from_utf8(&args[..len]).unwrap_or("");
    let mode = command.split_whitespace().last().unwrap_or("");
    if matches!(mode, "--machine" | "--directory" | "--directory-setup") && anyos_std::process::getuid() == 0 {
        directory::machine::run(mode == "--directory-setup");
        return;
    }
    if mode == "--directory-advanced" && anyos_std::process::getuid() == 0 {
        directory::run();
        return;
    }
    if mode == "--introduction" {
        introduction::run(false);
        return;
    }
    // Before the first sign-in. The desktop takes the end for a sign-in.
    if mode == "--first-start" {
        if !anyos_std::users::first_account_needed() {
            anyos_std::process::exit(1);
        }
        anyos_std::process::exit(introduction::run(true).map_or(1, u32::from));
    }
    // Behind it stands the place of the card.
    let mut words = command.split_whitespace().skip_while(|word| !word.starts_with("--graphics-"));
    match words.next() {
        Some("--graphics-driver") => return graphics_driver::run(words.next().unwrap_or("")),
        Some("--graphics-seen") => graphics_seen::run(words.next().unwrap_or("")),
        _ => {}
    }
    if mode == "--new-devices" {
        page_update::new_devices::run();
        return;
    }
    // Finder passes the path of the file as it is, also with spaces.
    let mut file = [0u8; anyos_std::process::ARGS_MAX];
    let file = anyos_std::process::args(&mut file).trim();
    let certificate = page_certificates::is_certificate(file).then(|| alloc::string::String::from(file));
    let start_page = match mode {
        _ if certificate.is_some() => BuiltinId::Certificates,
        "--profile" => BuiltinId::Profile,
        "--update" => BuiltinId::Update,
        "--sound" => BuiltinId::Sound,
        "--power" => BuiltinId::Power,
        "--display" => BuiltinId::Display,
        "--devices" => BuiltinId::Devices,
        "--rdp" => BuiltinId::Rdp,
        "--bluetooth" => BuiltinId::Bluetooth,
        "--network" => BuiltinId::Network,
        "--certificates" => BuiltinId::Certificates,
        _ => BuiltinId::Dashboard,
    };
    // A certificate comes with a file, which stays in its own window.
    let named = mode.starts_with("--").then_some(start_page);
    let shared = certificate.is_none();
    if shared && single_window::hand_over(named) {
        return;
    }
    let initial = pages.iter().position(|page| page.id == start_page).unwrap_or(0);

    let (width, height) = preferred_size(ui::screen_size());
    let win = ui::Window::new(t("Settings"), -1, -1, width, height);
    // The pages and the list scroll by themselves. A window that is smaller
    // than this gets a second scroll bar, so leave room for 200 % on 768 lines.
    win.set_min_size(480, 240);

    // ── Left: Sidebar ───────────────────────────────────────────────
    let tc = ui::theme::colors();
    let sidebar = ui::View::new();
    sidebar.set_dock(ui::DOCK_LEFT);
    sidebar.set_size(232, height);
    sidebar.set_color(tc.sidebar_bg);

    // Title and search stay in place; only the page list below scrolls.
    let sidebar_header = ui::View::new();
    sidebar_header.set_dock(ui::DOCK_TOP);
    sidebar_header.set_size(232, 94);
    sidebar_header.set_color(tc.sidebar_bg);

    let sidebar_scroll = ui::ScrollView::new();
    sidebar_scroll.set_dock(ui::DOCK_FILL);
    sidebar_scroll.set_color(tc.sidebar_bg);

    let sidebar_panel = ui::View::new();
    sidebar_panel.set_dock(ui::DOCK_TOP);
    sidebar_panel.set_auto_size(true);
    sidebar_panel.set_color(tc.sidebar_bg);

    // Title area
    let title_area = ui::View::new();
    title_area.set_dock(ui::DOCK_TOP);
    title_area.set_size(232, 46);

    let title_lbl = ui::Label::new(t("Settings"));
    title_lbl.set_position(14, 16);
    title_lbl.set_size(200, 28);
    title_lbl.set_font_size(18);
    title_lbl.set_text_color(tc.text);
    title_area.add(&title_lbl);

    sidebar_header.add(&title_area);

    // Search field
    let search = ui::SearchField::new();
    search.set_dock(ui::DOCK_TOP);
    search.set_size(200, 28);
    search.set_margin(12, 4, 16, 12);
    search.set_placeholder(t("Search settings"));
    search.on_text_changed(|_| { filter_pages(); });
    search.on_submit(|_| {
        if let Some(idx) = filter_pages() {
            switch_page(idx);
        }
    });
    sidebar_header.add(&search);
    sidebar.add(&sidebar_header);

    // Page items
    let mut sidebar_ids: Vec<u32> = Vec::new();
    let mut sidebar_label_ids: Vec<u32> = Vec::new();
    let mut group_ids = Vec::new();
    let mut last_group = "";

    for (i, page) in pages.iter().enumerate() {
        if page.group != last_group {
            let group = ui::Label::new(t(page.group));
            group.set_dock(ui::DOCK_TOP);
            group.set_size(232, 18);
            group.set_font_size(11);
            group.set_text_color(tc.text_secondary);
            group.set_margin(22, 8, 8, 2);
            sidebar_panel.add(&group);
            group_ids.push((group.id(), page.group));
            last_group = page.group;
        }

        let item = ui::View::new();
        item.set_dock(ui::DOCK_TOP);
        item.set_size(232, 32);
        item.set_margin(12, 1, 4, 1);
        item.set_style(ui::STYLE_RADIUS, 7);
        item.set_tooltip(&page.name);
        if i == initial { item.set_color(layout::selection()); }

        if let Some(icon) = layout::symbol(page.icon, 18) {
            icon.set_dock(ui::DOCK_LEFT);
            icon.set_margin(10, 7, 8, 7);
            item.add(&icon);
        }

        // Label
        let lbl = ui::Label::new(&page.name);
        lbl.set_dock(ui::DOCK_FILL);
        lbl.set_font_size(13);
        lbl.set_text_color(tc.text);
        lbl.set_padding(4, 8, 8, 8);
        item.add(&lbl);

        item.on_click_raw(sidebar_click_handler, i as u64);
        sidebar_ids.push(item.id());
        sidebar_label_ids.push(lbl.id());
        sidebar_panel.add(&item);
    }

    let empty = ui::Label::new(t("No matching settings"));
    empty.set_dock(ui::DOCK_TOP);
    empty.set_size(200, 32);
    empty.set_margin(16, 8, 8, 8);
    empty.set_text_color(tc.text_secondary);
    empty.set_visible(false);
    sidebar_panel.add(&empty);
    sidebar_scroll.add(&sidebar_panel);
    sidebar.add(&sidebar_scroll);
    win.add(&sidebar);

    // ── Right: Content ScrollView ───────────────────────────────────
    let content_scroll = ui::ScrollView::new();
    content_scroll.set_dock(ui::DOCK_FILL);
    content_scroll.set_color(tc.window_bg);

    win.add(&content_scroll);

    // ── Initialize state ────────────────────────────────────────────
    unsafe {
        APP = Some(AppState {
            pages,
            sidebar_ids,
            sidebar_label_ids,
            group_ids,
            sidebar_id: sidebar.id(),
            sidebar_header_id: sidebar_header.id(),
            search,
            empty_id: empty.id(),
            compact: false,
            scale: ui::theme::get_scale_factor(),
            active_idx: initial,
            content_scroll,
            sidebar_scroll_id: sidebar_scroll.id(),
            sidebar_panel_id: sidebar_panel.id(),
            win_id: win.id(),
            title_label_id: title_lbl.id(),
            bluetooth_watch: None,
            media_watch: None,
            mixer_watch: None,
            network_watch: None,
            certificate,
            rdp_watch: None,
        });
    }

    resize_navigation(width);
    win.on_resize(|_| {
        let s = app();
        // Where a window fits after a change of the resolution is up to the
        // compositor. Resizing here would undo a maximized window.
        let width = ui::Control::from_id(s.win_id).get_size().0;
        resize_navigation(width);
        let scale = ui::theme::get_scale_factor();
        if s.scale != scale {
            s.scale = scale;
            layout::refresh_symbols();
        }
    });

    // ── Menu bar ─────────────────────────────────────────────────
    build_menu();

    // set_theme is asynchronous. Rebuild only once the shared palette is ready.
    win.on_theme_changed(|_| invalidate_all_pages());
    build_page(initial);

    // ── Keyboard shortcuts ──────────────────────────────────────────
    win.on_key_down(|e| {
        if e.keycode == ui::KEY_ESCAPE {
            // Escape only clears the search. The window stays open like the Finder.
            if !search_text().is_empty() {
                ui::Control::from_id(app().search.id()).set_text("");
                filter_pages();
            }
        }
    });

    win.on_close(|_| {
        quit();
    });

    if shared {
        single_window::listen();
    }
    ui::run();
}

fn build_menu() {
    let t = anyos_std::i18n::t;
    let mut mb = ui::MenuBarBuilder::new()
        .menu(t("File"))
        .item(1, t("Quit"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = ui::MenuBar::set(app().win_id, menu_data);
    menu.on_item(|e| match e.item_id {
        1 => quit(),
        _ => {}
    });
}

fn quit() {
    single_window::stop();
    app().bluetooth_watch = None;
    app().media_watch = None;
    app().mixer_watch = None;
    app().network_watch = None;
    app().rdp_watch = None;
    page_update::shutdown();
    page_display_multimon::rollback_pending();
    ui::quit();
}

fn preferred_size(screen: (u32, u32)) -> (u32, u32) {
    (screen.0.saturating_sub(24).clamp(1, 960), screen.1.saturating_sub(142).clamp(1, 680))
}

fn resize_navigation(width: u32) {
    let compact = width < 820;
    let s = app();
    if compact == s.compact { return; }
    s.compact = compact;
    let sidebar = ui::Control::from_id(s.sidebar_id);
    sidebar.set_size(if compact { 60 } else { 232 }, sidebar.get_size().1);
    ui::Control::from_id(s.sidebar_header_id).set_visible(!compact);
    for &id in &s.sidebar_label_ids {
        ui::Control::from_id(id).set_visible(!compact);
    }
    filter_pages();
}

fn search_text() -> String {
    let mut text = [0u8; 128];
    let len = ui::Control::from_id(app().search.id()).get_text(&mut text) as usize;
    core::str::from_utf8(&text[..len.min(text.len())]).unwrap_or("").trim().to_lowercase()
}

fn filter_pages() -> Option<usize> {
    let query = search_text();
    let s = app();
    let unfiltered = query.is_empty() || s.compact;
    for &(id, _) in &s.group_ids {
        ui::Control::from_id(id).set_visible(unfiltered && !s.compact);
    }
    let mut first = None;
    for (i, page) in s.pages.iter().enumerate() {
        let visible = unfiltered || page.name.to_lowercase().contains(&query)
            || page.keywords.contains(&query);
        ui::Control::from_id(s.sidebar_ids[i]).set_visible(visible);
        if visible && first.is_none() { first = Some(i); }
    }
    ui::Control::from_id(s.empty_id).set_visible(first.is_none());
    ui::ScrollView::from_id(s.sidebar_scroll_id).set_scroll_offsets(0, 0);
    first
}

pub(crate) fn open_page(id: BuiltinId) {
    if let Some(idx) = app().pages.iter().position(|page| page.id == id) {
        if !search_text().is_empty() {
            ui::Control::from_id(app().search.id()).set_text("");
            filter_pages();
        }
        switch_page(idx);
    }
}

/// Read the page again if it is the one that is shown. Not for callbacks of
/// its own controls, which would lose their place.
pub(crate) fn refresh_page(id: BuiltinId) {
    let s = app();
    let idx = s.active_idx;
    if s.pages[idx].id == id && s.pages[idx].panel_id != 0 {
        ui::Control::from_id(s.pages[idx].panel_id).remove();
        s.pages[idx].panel_id = 0;
        build_page(idx);
    }
}

// ── Sidebar click handler ───────────────────────────────────────────────────

extern "C" fn sidebar_click_handler(_control_id: u32, _event_type: u32, userdata: u64) {
    switch_page(userdata as usize);
}

fn switch_page(idx: usize) {
    let s = app();
    if idx >= s.pages.len() || idx == s.active_idx {
        return;
    }

    let old_idx = s.active_idx;
    s.bluetooth_watch = None;
    s.media_watch = None;
    s.mixer_watch = None;
    s.network_watch = None;
    s.rdp_watch = None;
    s.active_idx = idx;

    // Update sidebar highlight
    let tc = ui::theme::colors();
    if old_idx < s.sidebar_ids.len() {
        let old_lbl = ui::Control::from_id(s.sidebar_ids[old_idx]);
        old_lbl.set_color(0x00000000);
        old_lbl.set_text_color(tc.text);
    }
    if idx < s.sidebar_ids.len() {
        let new_lbl = ui::Control::from_id(s.sidebar_ids[idx]);
        new_lbl.set_color(layout::selection());
        new_lbl.set_text_color(tc.text);
    }

    // Hide old panel
    if s.pages[old_idx].panel_id != 0 {
        let old_panel = ui::Control::from_id(s.pages[old_idx].panel_id);
        // Re-read hardware, network and usage data on each visit.
        if matches!(s.pages[old_idx].id, BuiltinId::Dashboard | BuiltinId::Devices | BuiltinId::Bluetooth | BuiltinId::Network | BuiltinId::Sound | BuiltinId::Rdp | BuiltinId::Certificates) {
            old_panel.remove();
            s.pages[old_idx].panel_id = 0;
        } else {
            old_panel.set_visible(false);
        }
    }

    s.content_scroll.set_scroll_offsets(0, 0);
    build_page(idx);
}

fn build_page(idx: usize) {
    let s = app();
    if idx >= s.pages.len() {
        return;
    }

    if s.pages[idx].panel_id != 0 {
        let panel = ui::Control::from_id(s.pages[idx].panel_id);
        panel.set_visible(true);
        return;
    }

    let scroll = &s.content_scroll;
    let panel_id = match s.pages[idx].id {
        BuiltinId::Dashboard => page_dashboard::build(scroll),
        BuiltinId::General => page_general::build(scroll),
        BuiltinId::Profile => page_profile::build(scroll),
        BuiltinId::Power => page_power::build(scroll),
        BuiltinId::Display => page_display::build(scroll),
        BuiltinId::Dock => page_dock::build(scroll),
        BuiltinId::Sound => page_sound::build(scroll, &mut s.mixer_watch),
        BuiltinId::Apps => page_apps::build(scroll),
        BuiltinId::FileTypes => page_file_types::build(scroll),
        BuiltinId::Devices => page_devices::build(scroll, &mut s.media_watch),
        BuiltinId::Keyboard => page_keyboard::build(scroll),
        BuiltinId::Mouse => page_mouse::build(scroll),
        BuiltinId::Bluetooth => page_bluetooth::build(scroll, &mut s.bluetooth_watch),
        BuiltinId::Network => page_network::build(scroll, &mut s.network_watch),
        BuiltinId::Certificates => page_certificates::build(scroll, s.certificate.take().as_deref()),
        BuiltinId::Rdp => page_rdp::build(scroll, &mut s.rdp_watch),
        BuiltinId::Update => page_update::build(scroll),
    };
    // Leave room for ScrollView's vertical bar so taller pages do not
    // acquire an unnecessary horizontal scrollbar in narrow windows.
    ui::Control::from_id(panel_id).set_margin(0, 0, 14, 0);
    s.pages[idx].panel_id = panel_id;
}

/// Reload translations and refresh the entire UI (sidebar labels, window title,
/// and all page content). Called from the language dropdown handler so the
/// Settings app updates immediately without a restart.
pub(crate) fn refresh_after_language_change() {
    anyos_std::i18n::init();
    let t = anyos_std::i18n::t;

    let s = app();

    // Update page names from freshly translated page definitions
    let new_pages = module_loader::builtin_pages();
    for (i, new_page) in new_pages.iter().enumerate() {
        if i < s.pages.len() {
            s.pages[i].name = new_page.name.clone();
        }
    }

    // Update sidebar text labels
    for (i, &lid) in s.sidebar_label_ids.iter().enumerate() {
        if i < s.pages.len() {
            ui::Control::from_id(lid).set_text(&s.pages[i].name);
        }
    }

    for &(id, group) in &s.group_ids {
        ui::Control::from_id(id).set_text(t(group));
    }
    for (idx, id) in s.sidebar_ids.iter().enumerate() {
        ui::Control::from_id(*id).set_tooltip(&s.pages[idx].name);
    }
    ui::Control::from_id(s.empty_id).set_text(t("No matching settings"));
    filter_pages();

    // Update sidebar title and window title
    ui::Control::from_id(s.title_label_id).set_text(t("Settings"));
    let win = ui::Window::from_id(s.win_id);
    win.set_title(t("Settings"));
    s.search.set_placeholder(t("Search settings"));
    build_menu();

    // Rebuild all content pages with new translations
    invalidate_all_pages();
}

/// Destroy all cached pages and rebuild the active one.
///
/// Called after a theme change so that every page picks up the new palette.
pub(crate) fn invalidate_all_pages() {
    page_display_multimon::rollback_pending();
    let s = app();
    s.bluetooth_watch = None;
    s.media_watch = None;
    s.mixer_watch = None;
    s.network_watch = None;
    s.rdp_watch = None;
    let tc = ui::theme::colors();

    // Update sidebar colours
    for id in [s.sidebar_id, s.sidebar_header_id, s.sidebar_scroll_id] {
        ui::Control::from_id(id).set_color(tc.sidebar_bg);
    }
    ui::Control::from_id(s.sidebar_panel_id).set_color(tc.sidebar_bg);
    s.content_scroll.set_color(tc.window_bg);

    ui::Control::from_id(s.title_label_id).set_text_color(tc.text);
    for &id in &s.sidebar_label_ids {
        ui::Control::from_id(id).set_text_color(tc.text);
    }
    for &(id, _) in &s.group_ids {
        ui::Control::from_id(id).set_text_color(tc.text_secondary);
    }
    ui::Control::from_id(s.empty_id).set_text_color(tc.text_secondary);
    // Update sidebar item highlights
    for (i, &sid) in s.sidebar_ids.iter().enumerate() {
        let item = ui::Control::from_id(sid);
        if i == s.active_idx {
            item.set_color(layout::selection());
        } else {
            item.set_color(0x00000000);
        }
    }

    // Kill any running wallpaper loading timer before destroying pages
    unsafe {
        if page_display::GLASSY_TIMER != 0 {
            ui::kill_timer(page_display::GLASSY_TIMER);
            page_display::GLASSY_TIMER = 0;
        }
        if page_display::WP_TIMER != 0 {
            ui::kill_timer(page_display::WP_TIMER);
            page_display::WP_TIMER = 0;
        }
    }

    // Destroy all cached pages and rebuild active
    let focus = keep_focus::leave();
    let active = s.active_idx;
    for page in &mut s.pages {
        if page.panel_id != 0 {
            ui::Control::from_id(page.panel_id).remove();
            page.panel_id = 0;
        }
    }
    build_page(active);
    keep_focus::come_back(focus);
}
