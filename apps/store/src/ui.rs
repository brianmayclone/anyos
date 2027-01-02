//! UI helpers — card creation, detail view population, category icons.

use crate::catalog::Coverage;
use crate::apkg::PkgStatus;
use crate::{apkg, art, lxe, AppState};
use alloc::vec::Vec;
mod detail;
mod market;
mod terms;
pub use market::settings;
pub use detail::{detail, Page};
use alloc::{format, string::String};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

// ─── Category → Tabler Icon Mapping ────────────────────────────────

/// Return a Tabler icon name for a package category.
pub fn category_icon(category: &str) -> &'static str {
    match category {
        "system" => "settings",
        "net" | "network" => "network",
        "dev" => "code",
        "editor" => "edit",
        "media" => "player-play",
        "audio" => "music",
        "office" => "file-text",
        "education" => "school",
        "graphics" => "palette",
        "games" | "game" => "device-gamepad-2",
        "utils" => "tool",
        "lib" => "package",
        "security" => "shield-lock",
        "shell" => "terminal-2",
        "web" => "world",
        "font" => "typography",
        "driver" => "cpu",
        _ => "package",
    }
}

/// Return a distinctive ARGB color for a package category icon.
pub fn category_color(category: &str) -> u32 {
    match category {
        "system" => 0xFF64D2FF,
        "net" | "network" => 0xFF5AC8FA,
        "dev" => 0xFFFF9F0A,
        "editor" => 0xFFBF5AF2,
        "media" | "audio" => 0xFFFF375F,
        "office" => 0xFF32ADE6,
        "education" => 0xFFBF5AF2,
        "graphics" => 0xFF30D158,
        "games" | "game" => 0xFFFF6482,
        "utils" => 0xFFFFD60A,
        "lib" => 0xFF64D2FF,
        "security" => 0xFF30D158,
        "shell" => 0xFF98989D,
        "web" => 0xFF5AC8FA,
        "font" => 0xFFAC8E68,
        "driver" => 0xFF98989D,
        _ => 0xFF8E8E93,
    }
}

pub const SIDE: u32 = 192;
/// The list of the sidebar starts here and scrolls when the window is low.
const LIST_TOP: i32 = 54;
const M: u32 = 26;
const NAV: &[(&str, &str, &[&str])] = &[
    ("Discover", "compass", &[]),
    ("Updates", "refresh", &[]),
    ("Installed", "circle-check", &[]),
    (
        "Creativity",
        "palette",
        &["audio", "media", "graphics", "editor"],
    ),
    ("Productivity", "briefcase", &["office", "productivity"]),
    ("Games", "device-gamepad-2", &["game", "games"]),
    ("Development", "code", &["dev", "shell"]),
    ("Internet", "world", &["network", "net", "web"]),
    ("Education", "school", &["education"]),
    (
        "Utilities",
        "tool",
        &[
            "system", "utils", "driver", "lib", "security", "font", "misc",
        ],
    ),
];

fn link() -> u32 {
    let tc = ui::theme::colors();
    if tc.window_bg & 255 < 128 {
        0xff75bbff
    } else {
        0xff0752b6
    }
}

pub fn matches(tab: usize, category: &str) -> bool {
    NAV.get(tab)
        .is_some_and(|(_, _, categories)| categories.contains(&category))
}

fn text(s: &str, x: i32, y: i32, w: u32, size: u32, color: u32, bold: bool) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_color(0);
    l.set_font_size(size);
    l.set_text_color(color);
    if bold {
        l.set_font(1);
    }
    l
}

fn glyph(name: &str, size: u32, color: u32) -> ui::ImageView {
    let iv = ui::ImageView::new(size, size);
    iv.set_system_icon(name, ui::IconType::Outline, color, size);
    iv
}

pub struct Sidebar {
    bar: ui::View,
    scroll: ui::ScrollView,
    list: ui::View,
    pub search: ui::SearchField,
    header: ui::Label,
    items: Vec<(ui::ImageView, ui::ImageView, ui::Label, ui::Label)>,
    refresh: ui::Label,
    refresh_icon: ui::ImageView,
    settings:ui::IconButton,
}

impl Sidebar {
    pub fn new(win: &ui::Window) -> Self {
        let tc = ui::theme::colors();
        let bar = ui::View::new();
        bar.set_color(tc.sidebar_bg);
        win.add(&bar);
        let search = ui::SearchField::new();
        search.set_position(13, 17);
        search.set_size(SIDE - 26, 30);
        search.set_placeholder(t("Search"));
        bar.add(&search);
        let scroll = ui::ScrollView::new();
        let list = ui::View::new();
        list.set_color(tc.sidebar_bg);
        scroll.add(&list);
        bar.add(&scroll);
        let header = text(
            t("Categories"),
            22,
            0,
            SIDE - 30,
            12,
            tc.text_secondary,
            true,
        );
        list.add(&header);
        let mut items = Vec::new();
        for (i, (title, name, _)) in NAV.iter().enumerate() {
            let bg = art::rounded(SIDE - 20, 32, 8, tc.control_hover);
            list.add(&bg);
            let icon = glyph(name, 19, tc.accent);
            list.add(&icon);
            let label = text(t(title), 46, 0, SIDE - 56, 14, tc.text, false);
            label.set_size(SIDE - 48, 26);
            label.on_click(move |_| crate::select(i));
            list.add(&label);
            // Extend the same click target across the glyph.
            let hit = text("", 10, 0, 36, 14, tc.text, false);
            hit.set_size(36, 32);
            hit.on_click(move |_| crate::select(i));
            list.add(&hit);
            items.push((bg, icon, label, hit));
        }
        let settings=ui::IconButton::new("");
        settings.set_size(28,28);
        settings.set_system_icon("settings",ui::IconType::Outline,tc.text_secondary,17);
        settings.set_tooltip(t("Store settings"));
        settings.on_click(|_|market::settings());
        bar.add(&settings);
        let refresh_icon = glyph("refresh", 16, tc.text_secondary);
        bar.add(&refresh_icon);
        let refresh = text(t("Refresh"), 46, 0, SIDE - 92, 13, tc.text_secondary, false);
        refresh.on_click(|_| crate::refresh());
        bar.add(&refresh);
        Self {
            bar,
            scroll,
            list,
            search,
            header,
            items,
            refresh,
            refresh_icon,
            settings,
        }
    }
    pub fn position(&self, h: u32, tab: usize) {
        let tc = ui::theme::colors();
        self.bar.set_size(SIDE, h);
        let stride = ((h as i32 - 141) / NAV.len() as i32).clamp(32, 38);
        self.scroll.set_position(0, LIST_TOP);
        // Keep the last visible row above the footer when the window is short.
        let space=h-LIST_TOP as u32-48;
        let step=stride as u32;
        let full=if space>=4*step+42 { (space-42)/step*step+42 }else{ (space-6)/step*step+6 };
        self.scroll.set_size(SIDE,if space>=step*NAV.len() as u32+42{space}else{full});
        // Next to it is room for the scroll bar.
        self.list.set_size(SIDE - 12, (stride * NAV.len() as i32 + 40) as u32);
        self.header.set_position(22, 13 + stride * (crate::INSTALLED as i32 + 1));
        for (i, (bg, icon, label, hit)) in self.items.iter().enumerate() {
            let y = 6 + stride * i as i32 + if i > crate::INSTALLED { 36 } else { 0 };
            bg.set_position(8, y);
            bg.set_visible(i == tab);
            icon.set_position(20, y + 5);
            label.set_position(46, y + 6);
            hit.set_position(10, y);
            label.set_text_color(if i == tab { link() } else { tc.text });
            label.set_font(u32::from(i == tab));
        }
        self.refresh.set_position(46, h as i32 - 39);
        self.settings.set_position(SIDE as i32-42,h as i32-44);
        self.refresh_icon.set_position(22, h as i32 - 38);
    }
}

// Match anyUI's theme::button_corner for actions drawn without a native button.
fn action_background(view: &ui::View, x: i32, y: i32, w: u32, h: u32, color: u32) {
    let shape = ui::View::new();
    shape.set_position(x, y);
    shape.set_size(w, h);
    shape.set_style(ui::STYLE_RADIUS, 7);
    shape.set_color(color);
    view.add(&shape);
}

fn pill(
    view: &ui::View,
    x: i32,
    y: i32,
    w: u32,
    name: &str,
    bg: u32,
    fg: u32,
    click: impl FnMut(&ui::ClickEvent) + 'static,
) -> ui::Label {
    action_background(view, x, y, w, 28, bg);
    let button = text(name, x, y, w, 12, fg, true);
    button.set_size(w, 28);
    button.set_text_align(ui::TEXT_ALIGN_CENTER);
    button.on_click(click);
    view.add(&button);
    button
}

/// The button that removes a program.
fn remove_pill(view: &ui::View, x: i32, y: i32, click: impl FnMut(&ui::ClickEvent) + 'static) {
    let tc = ui::theme::colors();
    let button = pill(view, x, y, 130, t("Remove"), tc.control_hover, tc.text, click);
    button.set_mark(ui::Mark::Delete);
}

fn activity(view: &ui::View, state: &AppState, index: usize, x: i32, y: i32, color: u32) -> bool {
    if !state
        .active
        .as_ref()
        .is_some_and(|key| *key == state.packages[index].key())
    {
        return false;
    }
    let ring = ui::Spinner::new();
    ring.set_size(24, 24);
    ring.set_position(x, y);
    ring.set_spinner_color(color);
    ring.set_progress(crate::progress::read());
    view.add(&ring);
    state.rings.borrow_mut().push(ring);
    true
}

fn feature(state: &AppState, x: i32, y: i32, w: u32, h: u32, blender: bool) {
    let view = &state.content;
    let (name, tag, subtitle) = if blender {
        ("Blender", "3D SPOTLIGHT", "Rendered on anyOS")
    } else {
        ("Visual Studio Code", "DEVELOPMENT", "Code editor and debugger")
    };
    let id = if blender { "blender" } else { "code" };
    let Some(index) = state.packages.iter().position(|p| p.linux.as_ref().is_some_and(|e| e.id == id)) else {
        return;
    };
    let pkg = &state.packages[index];
    let art = state.artwork.banner(w, h, blender);
    art.set_position(x, y);
    view.add(&art);
    let inset = if w < 300 { 16 } else { 22 };
    view.add(&text(
        t(tag),
        x + inset,
        y + 17,
        w - 24,
        11,
        0xffdeddff,
        true,
    ));
    let title = if blender || w >= 460 { name } else { "VS Code" };
    view.add(&text(title, x + inset, y + 43, w - 24, 31, 0xffffffff, true));
    view.add(&text(
        t(subtitle),
        x + inset,
        y + if h < 180 { 82 } else { 88 },
        w - 24,
        14,
        0xfff4efff,
        false,
    ));
    let size = if blender { 44 } else { (if w < 320 { w / 4 } else { w / 3 }).clamp(70, 122) };
    let icon = state.artwork.icon(pkg, size);
    if blender {
        icon.set_position(x + w as i32 - 58, y + 14);
    } else {
        icon.set_position(x + (w - size) as i32 - 12, y + ((h - size) / 2) as i32);
    }
    view.add(&icon);
    if activity(view, state, index, x + inset + 37, y + h as i32 - 46, 0xffffffff) {
        return;
    }
    pill(
        view,
        x + inset,
        y + h as i32 - if h < 180 { 42 } else { 48 },
        98,
        t(if pkg.present && pkg.bundle.is_some() {
            "Open"
        } else {
            "Details"
        }),
        0xfff8f8ff,
        0xff28417a,
        move |_| crate::action(index),
    );
}

fn fit(value: &str, width: u32, size: u16) -> String {
    // Limit expensive measurements of long repository descriptions.
    let mut end = value.len();
    if ui::measure_text(value, 0, size).0 <= width { return value.into(); }
    let dots = ui::measure_text("…", 0, size).0;
    let mut lo = 0;
    while end > lo + 1 {
        let mid = (end + lo) / 2;
        let part = &value[..value.floor_char_boundary(mid)];
        if ui::measure_text(part, 0, size).0 + dots <= width {
            lo = mid;
        } else {
            end = mid;
        }
    }
    format!("{}…", value[..value.floor_char_boundary(lo)].trim_end())
}

fn summary(pkg: &apkg::PackageInfo) -> &str {
    let description = pkg.description.trim();
    if !description.is_empty() && !description.starts_with("Debian · ") {
        let first = description.split_once(". ").map_or(description, |(first, _)| first);
        return first.strip_suffix('.').unwrap_or(first);
    }
    category_name(pkg)
}

fn category_name(pkg: &apkg::PackageInfo) -> &'static str {
    t(match pkg.category.as_str() {
        "games" | "game" => "Games",
        "web" | "net" | "network" => "Internet",
        "media" | "audio" | "graphics" => "Creativity",
        "office" | "editor" => "Productivity",
        "education" => "Education",
        "dev" => "Development",
        "system" => "System",
        "macos" => "macOS",
        _ => "Utilities",
    })
}

fn row(state: &AppState, index: usize, x: i32, y: i32, width: u32) {
    let pkg = &state.packages[index];
    let status = apkg::get_status(pkg, &state.installed);
    let tc = ui::theme::colors();
    let view = &state.content;
    let unsupported = pkg.unavailable();
    let suffix = if unsupported { 0 } else { 92 };
    // Keep the quick action outside the keyboard group of detail links.
    let hit = ui::View::new();
    hit.set_position(x, y);
    hit.set_size(width - suffix, 64);
    hit.set_color(0);
    let icon = state.artwork.icon(pkg, 48);
    icon.set_position(0, 9);
    hit.add(&icon);
    let label_width = width - 64 - suffix;
    let mut name = String::from(pkg.product_title());
    if ui::measure_text(&name, 1, 14).0 > label_width {
        while ui::measure_text(&name, 1, 14).0 + 15 > label_width && !name.is_empty() {
            name.pop();
        }
        name.push('…');
    }
    hit.add(&text(&name, 60, 9, label_width, 14, tc.text, true));
    let subtitle = fit(if unsupported { t("Not supported yet") } else { summary(pkg) }, label_width, 12);
    hit.add(&text(&subtitle, 60, 31, label_width, 12, tc.text_secondary, false));
    hit.on_click(move |_| {
        let s = crate::app();
        s.detail = Some(index);
        s.render();
    });
    view.add(&hit);
    if unsupported {return;}
    let action = if pkg.android.as_ref().is_some_and(|app| !app.runnable) {
        t("Details")
    } else if pkg.present && (pkg.bundle.is_some() || pkg.android.is_some()) && status != PkgStatus::Updatable {
        t("Open")
    } else {
        match status {
            PkgStatus::Installed => t("Details"),
            PkgStatus::Available => t("Get"),
            PkgStatus::Updatable => t("Update"),
        }
    };
    if !activity(view, state, index, x + width as i32 - 54, y + 16, link()) {
        pill(
            view,
            x + width as i32 - 84,
            y + 14,
            84,
            action,
            tc.control_hover,
            link(),
            move |_| crate::action(index),
        );
    }

}

/// Keep the loading indicator centered in the content pane on resize.
pub fn loading(state: &mut AppState, w: u32, h: u32, label: &str) {
    let tc = ui::theme::colors();
    let center = h as i32 / 2;
    let ring = ui::Spinner::new();
    ring.set_size(44, 44);
    ring.set_position(w as i32 / 2 - 22, center - 42);
    ring.set_spinner_color(tc.accent);
    ring.set_progress(state.catalog_job.as_ref().and_then(|job| job.percent));
    state.content.add(&ring);
    state.catalog_ring = Some(ring);
    let status = text(label, M as i32, center + 18, w - 2 * M, 15, tc.text_secondary, false);
    status.set_text_align(ui::TEXT_ALIGN_CENTER);
    state.content.add(&status);
}

pub fn browse(state: &mut AppState, w: u32, h: u32) {
    let view = &state.content;
    let tc = ui::theme::colors();
    let inner = w - 2 * M;
    let discover = state.discover();
    let title = if !state.search.is_empty() {
        t("Search results")
    } else {
        t(NAV[state.tab].0)
    };
    view.add(&text(title, M as i32, 14, inner, 28, tc.text, true));
    let rows = &state.rows;
    let mut top = 68;
    if !state.search.is_empty() {
        let label = t("Hide unsupported apps");
        let width = ui::measure_text(label, 0, 14).0 + 42;
        let filter = &state.android_filter;
        filter.set_size(width, 28);
        let y = if ui::measure_text(title, 1, 28).0 + width + 16 > inner {
            top += 32;
            57
        } else { 20 };
        filter.set_position((SIDE + w - M - width) as i32, y);
    }
    if discover && h >= 450 {
        let hero_h = (h / 3).clamp(160, 208);
        if inner >= 635 {
            let first = (inner - 14) * 56 / 100;
            feature(state, M as i32, 64, first, hero_h, true);
            feature(
                state,
                (M + first + 14) as i32,
                64,
                inner - first - 14,
                hero_h,
                false,
            );
        } else {
            feature(state, M as i32, 64, inner, hero_h, false);
        }
        top = hero_h + 80;
    }
    let narrow_search = !state.search.is_empty() && state.market.enabled && inner<520;
    if narrow_search{
        market::search(state,M as i32,top as i32,inner);
        top+=30;
    }
    let cols = (inner / 326).clamp(1, 3);
    let height = 74;
    let page_size = ((h.saturating_sub(top + 74)) / height).max(1) * cols;
    let pages = rows.len().div_ceil(page_size as usize).max(1);
    state.page = state.page.min(pages - 1);
    let header = if discover {
        t("Editor’s picks").into()
    } else if rows.len() == 1 {
        t("1 app").into()
    } else {
        format!("{} {}", rows.len(), t("apps"))
    };
    view.add(&text(
        &header,
        M as i32,
        top as i32,
        inner - 120,
        18,
        tc.text,
        true,
    ));
    if !state.search.is_empty() && !narrow_search{
        let start = ui::measure_text(&header,1,18).0+16;
        let space=inner.saturating_sub(start + if pages>1{172}else{0});
        market::search(state,(M+start) as i32,top as i32,space.min(325));
    }
    if pages > 1 {
        let right = (w - M) as i32;
        let count = text(
            &format!("{} / {}", state.page + 1, pages),
            right - 165,
            top as i32 + 2,
            90,
            12,
            tc.text_secondary,
            false,
        );
        count.set_text_align(ui::TEXT_ALIGN_RIGHT);
        view.add(&count);
        for forward in [false, true] {
            let enabled = if forward {
                state.page + 1 < pages
            } else {
                state.page > 0
            };
            let arrow = ui::IconButton::new("");
            arrow.set_system_icon(
                if forward {
                    "chevron-right"
                } else {
                    "chevron-left"
                },
                ui::IconType::Outline,
                if enabled { tc.accent } else { tc.text_disabled },
                20,
            );
            arrow.set_position(right - if forward { 28 } else { 60 }, top as i32);
            arrow.set_flat_style(true);
            arrow.set_size(28, 28);
            arrow.set_enabled(enabled);
            arrow.on_click(move |_| {
                let s = crate::app();
                if forward {
                    s.page += 1;
                } else {
                    s.page = s.page.saturating_sub(1);
                }
                s.render();
            });
            view.add(&arrow);
        }
    }
    top += 36;
    let col_width = (inner + 26) / cols;
    for (pos, group) in rows
        .iter()
        .skip(state.page * page_size as usize)
        .take(page_size as usize)
        .enumerate()
    {
        let i = pos as u32;
        let index = state.active.as_ref().and_then(|key| group.variants.iter()
            .copied().find(|&i| state.packages[i].key() == *key)).unwrap_or(group.selected);
        if state.packages[index].windows.is_some() && state.packages[index].product.is_none() {
            state.visible_shortcuts.push(index);
        }
        row(
            state,
            index,
            (M + (i % cols) * col_width) as i32,
            (top + (i / cols) * height) as i32,
            col_width - 26,
        );
    }
    if rows.is_empty() {
        let empty = if state.tab == crate::UPDATES && state.search.is_empty() {
            if state.refresh_pid.is_some() {
                t("Updating package index...")
            } else if state.refresh_failed && !crate::connected() {
                t("Check your internet connection and try again.")
            } else if state.refresh_failed {
                t("Failed to update index")
            } else {
                t("No updates available.")
            }
        } else {
            t("No matching apps.")
        };
        view.add(&text(
            empty,
            M as i32,
            top as i32,
            inner,
            14,
            tc.text_secondary,
            false,
        ));
    }
}
