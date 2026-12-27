//! UI helpers — card creation, detail view population, category icons.

use crate::catalog::Coverage;
use crate::apkg::{format_size, PkgStatus};
use crate::{apkg, art, lxe, AppState};
use alloc::vec::Vec;
use core::cell::Cell;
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
    ("anyOS", "apps", &[]),
    ("Debian", "package", &[]),
    ("Android", "brand-android", &[]),
    ("macOS", "device-laptop", &[]),
    ("Installed", "circle-check", &[]),
    ("Updates", "refresh", &[]),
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
        let refresh_icon = glyph("refresh", 16, tc.text_secondary);
        bar.add(&refresh_icon);
        let refresh = text(t("Refresh"), 46, 0, SIDE - 52, 13, tc.text_secondary, false);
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
        }
    }
    pub fn position(&self, h: u32, tab: usize) {
        let tc = ui::theme::colors();
        self.bar.set_size(SIDE, h);
        let stride = ((h as i32 - 141) / NAV.len() as i32).clamp(32, 38);
        self.scroll.set_position(0, LIST_TOP);
        self.scroll.set_size(SIDE, h - LIST_TOP as u32 - 48);
        // Next to it is room for the scroll bar.
        self.list.set_size(SIDE - 12, (stride * NAV.len() as i32 + 40) as u32);
        self.header.set_position(22, 13 + stride * (crate::UPDATES as i32 + 1));
        for (i, (bg, icon, label, hit)) in self.items.iter().enumerate() {
            let y = 6 + stride * i as i32 + if i > crate::UPDATES { 36 } else { 0 };
            bg.set_position(8, y);
            bg.set_visible(i == tab);
            icon.set_position(20, y + 5);
            label.set_position(46, y + 6);
            hit.set_position(10, y);
            label.set_text_color(if i == tab { link() } else { tc.text });
            label.set_font(u32::from(i == tab));
        }
        self.refresh.set_position(46, h as i32 - 39);
        self.refresh_icon.set_position(22, h as i32 - 38);
    }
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
    let shape = art::rounded(w, 28, 14, bg);
    shape.set_position(x, y);
    view.add(&shape);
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

fn activity(state: &AppState, index: usize, x: i32, y: i32, color: u32) -> bool {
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
    state.content.add(&ring);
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
    if activity(state, index, x + inset + 37, y + h as i32 - 46, 0xffffffff) {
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

fn badge(view: &ui::View, pkg: &apkg::PackageInfo, x: i32, y: i32, available: u32) {
    let tc = ui::theme::colors();
    let (platform, status) = if let Some(app) = &pkg.android {
        ("AXE", if app.runnable { "Alpha" } else { "Not supported yet" })
    } else if let Some(entry) = &pkg.linux {
        ("LXE", entry.coverage.label())
    } else if let Some(mac) = &pkg.mac {
        let coverage = if mac.tested { Coverage::Tested } else { Coverage::Limited };
        ("MXE", if mac.offered.is_some() { coverage.label() } else { "" })
    } else {
        ("anyOS", "")
    };
    let label = if status.is_empty() { platform.into() } else { format!("{platform} · {}", t(status)) };
    let label = fit(&label, available.saturating_sub(14), 10);
    let width = (ui::measure_text(&label, 0, 10).0 + 14).min(available);
    let bg = art::rounded(width, 17, 7, tc.control_bg);
    bg.set_position(x, y);
    view.add(&bg);
    let tag = text(&label, x, y, width, 10, tc.text_secondary, false);
    tag.set_size(width, 17);
    tag.set_text_align(ui::TEXT_ALIGN_CENTER);
    view.add(&tag);
}

fn row(state: &AppState, index: usize, x: i32, y: i32, width: u32) {
    let pkg = &state.packages[index];
    let status = apkg::get_status(pkg, &state.installed);
    let tc = ui::theme::colors();
    let view = &state.content;
    let icon = state.artwork.icon(pkg, 48);
    icon.set_position(x, y + 9);
    view.add(&icon);
    let label_width = width - 156;
    let mut name = String::from(pkg.title());
    if ui::measure_text(&name, 1, 14).0 > label_width {
        while ui::measure_text(&name, 1, 14).0 + 15 > label_width && !name.is_empty() {
            name.pop();
        }
        name.push('…');
    }
    view.add(&text(&name, x + 60, y + 1, label_width, 14, tc.text, true));
    let subtitle = fit(summary(pkg), label_width, 12);
    view.add(&text(&subtitle, x + 60, y + 23, label_width, 12, tc.text_secondary, false));
    badge(view, pkg, x + 60, y + 46, width - 65);
    // Icon, name and description all lead to the details.
    let hit = text("", x, y, width - 92, 12, tc.text, false);
    hit.set_size(width - 92, 64);
    hit.on_click(move |_| {
        let s = crate::app();
        s.detail = Some(index);
        s.render();
    });
    view.add(&hit);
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
    if !activity(state, index, x + width as i32 - 54, y + 16, link()) {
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
    let divider = ui::Divider::new();
    divider.set_size(width - 60, 1);
    divider.set_position(x + 60, y + 66);
    view.add(&divider);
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
    let rows = state.results();
    let mut top = 68;
    if state.tab == crate::ANDROID {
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
    if state.tab == crate::ANDROID && state.catalog_job.is_some()
        && state.search.is_empty() && rows.is_empty()
    {
        loading(state, w, h, t("Loading Android apps…"));
        return;
    }
    if discover {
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
    let cols = (inner / 326).clamp(1, 3);
    let height = 74;
    let page_size = ((h.saturating_sub(top + 74)) / height).max(1) * cols;
    let pages = rows.len().div_ceil(page_size as usize).max(1);
    state.page = state.page.min(pages - 1);
    let header = if discover {
        t("Editor’s picks").into()
    } else if state.tab == crate::ANDROID {
        match rows.len() {
            1 => format!("Android  ·  {}", t("1 app")),
            n => format!("Android  ·  {n} {}", t("apps")),
        }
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
    for (pos, &index) in rows
        .iter()
        .skip(state.page * page_size as usize)
        .take(page_size as usize)
        .enumerate()
    {
        let i = pos as u32;
        row(
            state,
            index,
            (M + (i % cols) * col_width) as i32,
            (top + (i / cols) * height) as i32,
            col_width - 26,
        );
    }
    if rows.is_empty() {
        let empty = if state.tab == crate::ANDROID && !state.hide_unsupported && state.search.is_empty() {
            t("No verified Android apps available. Try Refresh.")
        } else if state.tab == crate::UPDATES {
            t("No updates available.")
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

/// Places the parts of a page below each other. Each has its usual place and
/// moves down if longer texts above it need the room.
struct Flow {
    x: i32,
    width: u32,
    /// A low window has no room for the usual gaps.
    low: bool,
    bottom: Cell<i32>,
    /// Where the next button of the row begins
    button: Cell<Option<(i32, i32)>>,
}

impl Flow {
    fn at(&self, usual: i32) -> i32 {
        if self.low { self.bottom.get() } else { self.bottom.get().max(usual) }
    }

    /// The next button, in a row of its own if this one is full.
    fn button(&self, usual: i32, width: u32) -> (i32, i32) {
        let (mut x, mut y) = self.button.get().unwrap_or_else(|| (self.x, self.at(usual).max(self.bottom.get() + 8)));
        if x > self.x && x + width as i32 > self.x + self.width as i32 {
            (x, y) = (self.x, y + 42);
        }
        self.button.set(Some((x + width as i32 + 16, y)));
        self.bottom.set(y + 42);
        (x, y)
    }
}

pub fn detail(state: &AppState, index: usize, w: u32, h: u32) {
    let view = &state.content;
    let pkg = &state.packages[index];
    let tc = ui::theme::colors();
    let inner = w - 2 * M;
    let x = M as i32;
    pill(
        view,
        x,
        24,
        100,
        t("Back"),
        tc.control_hover,
        link(),
        |_| {
            let s = crate::app();
            s.detail = None;
            s.render();
        },
    );
    let icon = state.artwork.icon(pkg, 90);
    icon.set_position(x, 86);
    view.add(&icon);
    view.add(&text(
        pkg.title(),
        x + 110,
        89,
        inner - 110,
        24,
        tc.text,
        true,
    ));
    let width = inner - 110;
    view.add(&text(&fit(summary(pkg), width, 14), x + 110, 123, width, 14, tc.text_secondary, false));
    badge(view, pkg, x + 110, 154, width);
    let metadata = if let Some(app) = &pkg.android {
        let source = libaxe::source(app.source).map_or_else(|| t("Official release"), |s| s.name);
        format!("{}  ·  {}  ·  {}", source, pkg.version, app.id)
    } else if let Some(app) = &pkg.linux {
        format!("{}  ·  {}", category_name(pkg), app.id)
    } else if let Some(mac) = &pkg.mac {
        let parts = [mac.source, pkg.version.as_str(), mac.bundle.as_str()];
        parts.iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("  ·  ")
    } else {
        format!("{}  ·  {}", pkg.version, category_name(pkg))
    };
    view.add(&text(&fit(&metadata, inner, 12), x, 185, inner, 12, tc.text_secondary, false));
    let flow = Flow { x, width: inner, low: h < 480, bottom: Cell::new(213), button: Cell::new(None) };
    let line = |s: &str, y: i32, sz: u32, color: u32| {
        let y = flow.at(y);
        let mut part = String::new();
        let mut offset = y;
        for word in s.split_whitespace() {
            if ui::measure_text(&format!("{part} {word}"), 0, sz as u16).0 > inner {
                view.add(&text(&part, x, offset, inner, sz, color, false));
                offset += sz as i32 + 6;
                part.clear();
            }
            if !part.is_empty() {
                part.push(' ');
            }
            part.push_str(word);
        }
        let last = text(&part, x, offset, inner, sz, color, false);
        view.add(&last);
        flow.bottom.set(offset + sz as i32 + 12);
        last
    };
    let body = pkg.description.trim();
    let remaining = body.split_once(". ").map_or("", |(_, rest)| rest);
    let notes = if ui::measure_text(summary(pkg), 0, 14).0 > width { body } else { remaining };
    if !notes.is_empty() {
        line(&fit(notes, inner * 2 - 60, 15), 213, 15, tc.text);
    }
    if activity(state, index, x, flow.at(311), link()) {
        flow.bottom.set(flow.at(311) + 32);
        line(
            t(if state.removing {
                "Removing"
            } else {
                "Installing"
            }),
            352,
            15,
            tc.text_secondary,
        );
        return;
    }
    if let Some(app) = &pkg.android {
        let message = if app.runnable {
            t("Your data stays on this computer until you remove the app.")
        } else {
            t("AXE cannot run this app yet.")
        };
        line(message, 310, 14, tc.text_secondary);
        if state.catalog_job.is_some() {
            line(t("Updating package index..."), 398, 14, tc.text_secondary);
            return;
        }
        if app.runnable {
            let (x, y) = flow.button(398, 122);
            pill(view, x, y, 122, if pkg.present { t("Open") } else { t("Install") },
                tc.accent, 0xffffffff, move |_| {
                    if crate::app().packages[index].present { crate::action(index); }
                    else { crate::install_package(index, false); }
                });
        }
        if pkg.present {
            let (x, y) = flow.button(398, 130);
            remove_pill(view, x, y, move |_| crate::install_package(index, true));
            if app.runnable && app.update {
                let (x, y) = flow.button(398, 130);
                pill(view, x, y, 130, t("Update"), tc.control_hover, link(),
                    move |_| crate::install_package(index, false));
            }
        }
    } else if let Some(entry) = &pkg.linux {
        let note=match entry.id.as_str(){
            "audacity"=>"A plug-in helper can close unexpectedly on exit.",
            "teams-web"=>"Installs Firefox ESR and a Teams web shortcut. Firefox reports reduced protection on LXE. Avoid sensitive accounts.",
            "chatgpt"|"claude-desktop"|"code"|"slack-desktop"=>"LXE downloads the official Linux package and verifies it before installation.",
            "claude-code"=>"Opens in Terminal. LXE downloads the official Linux package and verifies it. Requires an Anthropic account.",
            "geekbench"=>"Downloaded from Primate Labs. Use lxe geekbench in Terminal. Benchmarks may upload system details.",
            "google-chrome-stable"=>"Select your original Linux x64 package. Use Chrome for local files in an isolated environment.",
            "minecraft-launcher"=>"Choose the official Minecraft.deb package. Playing requires an account and a game license.",
            "mosaic"=>"Select the Linux x86-64 executable built from the anyOS Mosaic example.",
            "vulkan-tools"=>"Run lxe vulkan --cube to open the demo.",
            "feh"|"xloadimage"=>"Open images with this viewer from the LXE shell.",
            "default-jre"|"nodejs"|"gh"|"rustc"|"cargo"=>"Use this command-line tool in LXE Shell.",
            _ if entry.coverage==Coverage::Experimental=>"This Debian package has not been tested on anyOS. It may fail to install or run.",
            _=>"Desktop launchers appear directly in Applications.",
        };
        line(t(note), 213, 13, tc.text_secondary);
        let config = liblxecore::config::LxeConfig::load();
        let ready = lxe::ready(&config);
        if pkg.present && ready {
            if pkg.bundle.is_some() {
                let (x, y) = flow.button(312, 124);
                pill(
                    view,
                    x,
                    y,
                    124,
                    t("Open"),
                    tc.accent,
                    0xffffffff,
                    move |_| crate::action(index),
                );
            } else {
                line(t("Installed"), 312, 15, tc.text).set_mark(ui::Mark::Success);
                line(
                    t("No desktop launcher is available."),
                    346,
                    13,
                    tc.text_secondary,
                );
            }
            if pkg.outdated {
                let (x, y) = flow.button(398, 130);
                pill(view, x, y, 130, t("Update"), tc.control_hover, link(),
                    move |_| crate::install_linux(index, false));
            }
            if lxe::removable(&config, entry) {
                let (x, y) = flow.button(398, 130);
                remove_pill(view, x, y, move |_| crate::remove_linux(index));
            }
            return;
        }
        let choice = if !ready {
            line(t("This app needs LXE. Set it up first?"), 310, 16, tc.text);
            line(
                t("The store will download the Linux environment, then install this app."),
                340,
                13,
                tc.text_secondary,
            );
            t("Install LXE and app")
        } else {
            line(t("LXE is ready"), 310, 15, tc.text).set_mark(ui::Mark::Success);
            line(
                t("Installation may download additional packages."),
                340,
                13,
                tc.text_secondary,
            );
            match entry.id.as_str() {
                "google-chrome-stable" | "minecraft-launcher" | "mosaic" => t("Choose file"),
                _ => t("Install"),
            }
        };
        let confirm = ui::Button::new(choice);
        let (left, top) = flow.button(399, 232);
        confirm.set_position(left, top);
        confirm.set_size(232, 34);
        confirm.set_color(tc.accent);
        confirm.set_enabled(state.install.is_none());
        view.add(&confirm);
        confirm.on_click(move |_| crate::install_linux(index, !ready));
        let cancel = ui::Button::new(t("Cancel"));
        let (left, top) = flow.button(399, 118);
        cancel.set_position(left, top);
        cancel.set_size(118, 34);
        view.add(&cancel);
        cancel.on_click(|_| {
            let s = crate::app();
            s.detail = None;
            s.render();
        });
    } else if pkg.mac.is_some() {
        mac_detail(state, index, &flow, &line);
    } else {
        let status = apkg::get_status(pkg, &state.installed);
        if pkg.size != 0 {
            line(
                &format!("{}  ·  {}", pkg.pkg_type, format_size(pkg.size)),
                260,
                13,
                tc.text_secondary,
            );
        }
        if !pkg.depends.is_empty() {
            line(&pkg.depends.join(", "), 290, 13, tc.text_secondary);
        }
        if status != PkgStatus::Installed {
            let (x, y) = flow.button(312, 122);
            pill(
                view,
                x,
                y,
                122,
                if status == PkgStatus::Updatable {
                    t("Update")
                } else {
                    t("Install")
                },
                tc.accent,
                0xffffffff,
                move |_| crate::install_package(index, false),
            );
        } else if pkg.bundle.is_some() {
            let (x, y) = flow.button(312, 122);
            pill(
                view,
                x,
                y,
                122,
                t("Open"),
                tc.accent,
                0xffffffff,
                move |_| crate::action(index),
            );
        }
        if status == PkgStatus::Installed && pkg.bundle.is_none() {
            line(t("Installed"), 312, 15, tc.text).set_mark(ui::Mark::Success);
            line(
                t("No desktop launcher is available."),
                346,
                13,
                tc.text_secondary,
            );
        }
        if state.installed.iter().any(|p| p.name == pkg.name) {
            let (x, y) = flow.button(312, 130);
            remove_pill(view, x, y, move |_| crate::install_package(index, true));
        }
    }
}

fn mac_detail(state: &AppState, index: usize, flow: &Flow, line: &dyn Fn(&str, i32, u32, u32) -> ui::Label) {
    let view = &state.content;
    let pkg = &state.packages[index];
    let tc = ui::theme::colors();
    let offered = pkg.mac.as_ref().is_some_and(|mac| mac.offered.is_some());
    if offered {
        line(t("anyOS downloads this app from its maker and checks it before installation. The first start takes longer."), 262, 13, tc.text_secondary);
        line(&format!("{}: {}", t("Download"), format_size(pkg.size)), 316, 13, tc.text_secondary);
    }
    let first = if pkg.present { "Open" } else { "Install" };
    let (x, y) = flow.button(398, 122);
    pill(view, x, y, 122, t(first), tc.accent, 0xffffffff, move |_| {
        let pkg = &crate::app().packages[index];
        match &pkg.bundle {
            Some(path) if pkg.present => crate::open_bundle(&path.clone()),
            _ => crate::install_package(index, false),
        }
    });
    if pkg.present {
        let (x, y) = flow.button(398, 130);
        remove_pill(view, x, y, move |_| crate::install_package(index, true));
        if offered && pkg.outdated {
            let (x, y) = flow.button(398, 130);
            pill(view, x, y, 130, t("Update"), tc.control_hover, link(), move |_| crate::install_package(index, false));
        }
    }
}
