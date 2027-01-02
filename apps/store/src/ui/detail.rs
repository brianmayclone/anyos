//! One responsive page for every Store edition. The package key owns selection,
//! the gallery owns only photos of that edition and never holds widget handles.
use super::*;
use crate::{
    gallery::Gallery,
    identity::Platform,
    layout::{wrap, Layout},
    metadata::{self, Metadata},
};
mod actions;
mod cards;
mod notes;
mod sections;
mod symbols;

#[derive(Default)]
pub struct Page {
    pub gallery: Gallery,
    scroll: Option<ui::ScrollView>,
    panels: Option<Panels>,
    offset: i32,
    key: Option<crate::catalog::PackageKey>,
    more: bool,
    preview: Option<ui::Window>,
}
// Keep the header, edition choices and actions alive while photos arrive.
// In the narrow layout the information and actions move with the description.
struct Panels {
    page: ui::View,
    pictures: ui::View,
    photos: sections::Photos,
    description: ui::View,
    license: ui::View,
    layout: Layout,
    top: i32,
    right_bottom: i32,
    height: u32,
}

impl Panels {
    fn update(&mut self, gallery: &Gallery) {
        let photos = self.photos.append(gallery, &self.pictures, &self.layout);
        let width = self.layout.x as u32 + self.layout.left;
        self.pictures.set_size(width, photos as u32);
        self.pictures.set_visible(photos > 0);
        let y = self.top + photos;
        self.description.set_position(0, y);
        let bottom = (y + self.description.get_size().1 as i32).max(self.right_bottom);
        self.license.set_position(0, bottom);
        let full = bottom as u32 + self.license.get_size().1 + 34;
        self.page.set_size(self.page.get_size().0, full.max(self.height));
    }
}

impl Page {
    pub fn update_photos(&mut self) {
        if let Some(panels) = &mut self.panels {
            panels.update(&self.gallery);
        }
    }

    pub fn before_clear(&mut self, showing: bool) {
        self.panels = None;
        if let Some(old) = self.scroll.take() {
            self.offset = old.scroll_offsets().1;
        }
        if !showing {
            self.gallery.clear();
            self.key = None;
        }
    }
}

fn evidence(pkg: &apkg::PackageInfo) -> &'static str {
    if pkg.level() == Some(3)
        && pkg.linux.as_ref().is_some_and(|app| app.coverage == Coverage::Limited)
    {
        return t(Coverage::Limited.label());
    }
    t(match pkg.level() {
        Some(3) => Coverage::Tested.label(),
        Some(2) => Coverage::Limited.label(),
        Some(1) => "Started",
        Some(0) if pkg.product.is_some() || pkg.android.as_ref().is_some_and(|a| !a.runnable) => {
            "Not supported yet"
        }
        Some(0) => "Test failed",
        _ => Coverage::Experimental.label(),
    })
}

fn edition(pkg: &apkg::PackageInfo, ready: bool) -> Metadata {
    let (platform, id) = pkg.source_id();
    if let Some(p) = &pkg.product {
        return Metadata {
            publisher: p.publisher.clone(),
            version: if p.version.eq_ignore_ascii_case("unknown") {
                String::new()
            } else {
                p.version.clone()
            },
            website: p.website.clone(),
            license: p.license.clone(),
            screenshots: p.screenshots.clone(),
            download: p.size,
            ..Default::default()
        };
    }
    let mut m = metadata::lookup(platform, id, anyos_std::i18n::lang());
    if platform == Platform::Android && m.version != pkg.version {
        m = Metadata::default();
    }
    if platform != Platform::Linux {
        m.version = pkg.version.clone();
    }
    if m.download == 0 {
        m.download = pkg.size;
    }
    if m.installed == 0 {
        m.installed = pkg.size_installed;
    }
    if platform == Platform::Linux && m.estimate && !ready {
        // Cold Bookworm profile, 111 base archives plus compressed index.
        if m.download > 0 {
            m.download = m.download.saturating_add(60_763_885);
        }
        if m.installed > 0 {
            m.installed = m.installed.saturating_add(198_432_768);
        }
    }
    m
}

fn size(n: u64, estimate: bool) -> String {
    if n == 0 {
        return String::new();
    }
    let approx = if estimate { "≈" } else { "" };
    if n >= 1_000_000 {
        format!("{}{} MB", approx, n.saturating_add(500_000) / 1_000_000)
    } else {
        format!("{}{} kB", approx, (n + 999) / 1000)
    }
}

fn heading(view: &ui::View, s: &str, x: i32, y: i32, w: u32) {
    view.add(&text(t(s), x, y, w, 18, ui::theme::colors().text, true));
}

pub fn detail(state: &mut AppState, index: usize, w: u32, h: u32) {
    let key = state.packages[index].key();
    if state.edition_page.key.as_ref() != Some(&key) {
        if matches!(state.packages[index].refresh_shortcut(), apkg::ShortcutChange::Replaced) {
            state.reload();
            return;
        }
        state.edition_page.key = Some(key);
        state.edition_page.offset = 0;
        state.edition_page.more = false;
    }
    let pkg = &state.packages[index];
    let ready = lxe::ready(&liblxecore::config::LxeConfig::load());
    let m = edition(pkg, ready);
    state.edition_page.gallery.select(&m.screenshots);
    let tc = ui::theme::colors();
    let scroll = ui::ScrollView::new();
    let height = h.saturating_sub(54);
    scroll.set_size(w, height);
    scroll.set_color(tc.window_bg);
    let view = ui::View::new();
    view.set_color(tc.window_bg);
    let width = w - 12;
    let l = Layout::new(width);
    view.set_size(width, h);
    scroll.add(&view);
    state.content.add(&scroll);
    let x = l.x;
    let back = glyph("chevron-left", 18, link());
    back.set_position(x, 13);
    view.add(&back);
    let label = text(t("Back"), x + 21, 10, 120, 13, link(), true);
    view.add(&label);
    let hit = text("", x, 4, 126, 24, 0, false);
    hit.on_click(|_| crate::app().leave_detail());
    view.add(&hit);
    let icon = state.artwork.icon(pkg, l.icon);
    icon.set_position(x, 42);
    view.add(&icon);
    let tx = x + l.icon as i32 + 13;
    let notice = pkg.unavailable().then(|| t("Not supported yet"));
    let action_width = notice.map_or(130, |s| ui::measure_text(s, 1, 12).0 + 8);
    let inline = !l.compact && action_width + l.icon + 26 + 120 <= l.inner;
    let tw = l.inner - l.icon - 13 - if inline { action_width + 13 } else { 0 };
    let fs = if l.compact { 20 } else { 27 };
    view.add(&text(
        &fit(pkg.product_title(), tw, fs),
        tx,
        45,
        tw,
        fs as u32,
        tc.text,
        true,
    ));
    view.add(&text(
        &fit(&m.publisher, tw, 14),
        tx,
        81,
        tw,
        14,
        tc.text_secondary,
        false,
    ));
    view.add(&text(
        &fit(summary(pkg), tw, 14),
        tx,
        107,
        tw,
        14,
        tc.text,
        false,
    ));
    let mut y = 42 + l.icon as i32 + 13;
    let right_edge = x + l.inner as i32;
    let ay = if inline {
        42 + (l.icon as i32 - 34) / 2
    } else {
        y += 47;
        y - 47
    };
    if let Some(notice) = notice {
        let w = action_width.min(l.inner);
        let label = text(notice, right_edge - w as i32, ay + 5, w, 12, tc.text_secondary, true);
        label.set_text_align(ui::TEXT_ALIGN_RIGHT);
        view.add(&label);
    } else {
        let ax = if inline { right_edge - 130 } else { tx };
        actions::primary(state, &view, index, ax, ay, ready);
    }
    y = sections::stats(&view, &l, pkg, &m, y);
    let mut right = cards::cards(state, &view, &l, index, y, ready);
    if !l.split {
        y = right;
    }
    let top = y;
    let page = view;
    let pictures = ui::View::new();
    pictures.set_position(0, top);
    pictures.set_color(tc.window_bg);
    page.add(&pictures);
    let view = ui::View::new();
    view.set_color(tc.window_bg);
    page.add(&view);
    y = 0;
    let body = if m.description.is_empty() {
        pkg.description.as_str()
    } else {
        &m.description
    };
    if !body.is_empty() && !body.starts_with("Debian · ") {
        heading(&view, "About", x, y, l.left);
        y += 34;
        let lines = wrap(body, l.left, |v| ui::measure_text(v, 0, 14).0);
        let short = lines.len() > 6 && !state.edition_page.more;
        for line in lines.iter().take(if short { 6 } else { lines.len() }) {
            if line.is_empty() {
                y += 8;
            } else {
                view.add(&text(line, x, y, l.left, 14, tc.text, false));
                y += 21;
            }
        }
        if short {
            let more = text(t("Read more"), x, y, l.left, 14, link(), true);
            more.on_click(|_| {
                let s = crate::app();
                s.edition_page.more = true;
                s.render();
            });
            view.add(&more);
            y += 26;
        }
        y += 21;
    }
    let note = notes::notes(pkg, &m.version);
    if !note.is_empty() {
        heading(&view, "What works on anyOS", x, y, l.left);
        y += 34;
        for line in wrap(&note, l.left, |v| ui::measure_text(v, 0, 14).0) {
            view.add(&text(&line, x, y, l.left, 14, tc.text, false));
            y += 21;
        }
        y += 21;
    }
    let info = if l.split { &page } else { &view };
    right = sections::info(state, info, &l, pkg, &m, if l.split { right } else { y });
    right = actions::secondary(state, info, index, l.right_x, right, ready);
    if !l.split {
        y = right;
    }
    view.set_size(x as u32 + l.left, y as u32);
    let license = ui::View::new();
    license.set_color(tc.window_bg);
    let license_height = sections::license(&license, &l, &m, 0);
    license.set_size(width, license_height as u32);
    license.set_visible(license_height > 0);
    page.add(&license);
    let mut panels = Panels {
        photos: sections::Photos::default(),
        page, pictures, description: view, license, layout: l, top, right_bottom: right, height,
    };
    panels.update(&state.edition_page.gallery);
    let full = panels.page.get_size().1;
    scroll.set_scroll_offsets(0, state.edition_page.offset.min((full - height) as i32));
    state.edition_page.panels = Some(panels);
    state.edition_page.scroll = Some(scroll);
}
