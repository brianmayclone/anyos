//! Drawing code: sidebar, contact list, detail card, editor, accounts and tools pages.
//! The layout follows the App Store: a tinted sidebar, large rounded cards, pill buttons.
use crate::{app, art, AppState, Editor, Nav};
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;
use libcontacts::{Contact, Format, SyncMode};
use libvcard::model::{Address, Labeled};
use ui::Widget;

pub const SIDE: u32 = 200;
pub const PAGE: usize = 120;
const LISTW: u32 = 310;
const ROW: i32 = 56;
const LABELS: [&str; 4] = ["home", "work", "cell", "other"];

/// (key, label) of the single-line fields in the edit form, in display order.
const FIELDS: [(&str, &str); 17] = [
    ("given", "First name"),
    ("family", "Last name"),
    ("nick", "Nickname"),
    ("org", "Company"),
    ("title", "Job title"),
    ("email0", "E-mail"),
    ("email1", "E-mail"),
    ("email2", "E-mail"),
    ("phone0", "Phone"),
    ("phone1", "Phone"),
    ("phone2", "Phone"),
    ("street", "Street"),
    ("postal", "Postal code"),
    ("city", "City"),
    ("country", "Country"),
    ("birthday", "Birthday"),
    ("url", "Website"),
];

// ───────────────────────────── helpers ─────────────────────────────

fn link() -> u32 {
    let tc = ui::theme::colors();
    if tc.window_bg & 255 < 128 { 0xff75bbff } else { 0xff0752b6 }
}

/// Centred text that wraps at word boundaries, one label per line.
fn paragraph(v: &ui::View, s: &str, x: i32, mut y: i32, w: u32, color: u32, bold: bool) {
    let mut line = String::new();
    for word in s.split(' ').map(Some).chain([None]) {
        let mut next = line.clone();
        if let Some(word) = word {
            if !next.is_empty() {
                next.push(' ');
            }
            next.push_str(word);
            if line.is_empty() || ui::measure_text(&next, bold as u16, 14).0 <= w {
                line = next;
                continue;
            }
        }
        let l = text(&line, x, y, w, 14, color, bold);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        v.add(&l);
        y += 21;
        line = word.map(String::from).unwrap_or_default();
    }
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
    let (name, kind) = match name.strip_suffix("-filled") {
        Some(name) => (name, ui::IconType::Filled),
        None => (name, ui::IconType::Outline),
    };
    if let Some(icon) = ui::Icon::system(name, kind, color, size) {
        iv.set_pixels(&icon.pixels, size, size);
    }
    iv
}

/// Elide `s` with an ellipsis so that it fits into `width` pixels.
fn fit(s: &str, bold: bool, size: u32, width: u32) -> String {
    let font = u16::from(bold);
    if ui::measure_text(s, font, size as u16).0 <= width {
        return s.into();
    }
    let mut out = String::from(s);
    while !out.is_empty() && ui::measure_text(&out, font, size as u16).0 + 14 > width {
        out.pop();
    }
    out.push('…');
    out
}

fn pill(view: &ui::Container, x: i32, y: i32, w: u32, name: &str, bg: u32, fg: u32, click: impl FnMut(&ui::ClickEvent) + 'static) -> ui::Label {
    let shape = art::rounded(w, 30, 15, bg);
    shape.set_position(x, y);
    view.add(&shape);
    let b = text(name, x, y + 1, w, 12, fg, true);
    b.set_size(w, 28);
    b.set_text_align(ui::TEXT_ALIGN_CENTER);
    b.on_click(click);
    view.add(&b);
    b
}

fn avatar(view: &ui::Container, c: &Contact, x: i32, y: i32, size: u32) {
    let color = crate::avatar_color(&c.display());
    let circle = if size >= 64 { art::gradient_circle(size, color) } else { art::circle(size, color) };
    circle.set_position(x, y);
    view.add(&circle);
    let fs = size * 2 / 5;
    let l = text(&c.initials(), x, y + (size as i32 - fs as i32 - 10) / 2 + 1, size, fs, 0xffffffff, true);
    l.set_text_align(ui::TEXT_ALIGN_CENTER);
    view.add(&l);
}

fn card(view: &ui::Container, x: i32, y: i32, w: u32, h: u32) {
    let tc = ui::theme::colors();
    let bg = art::rounded(w, h, 12, tc.card_bg);
    bg.set_position(x, y);
    view.add(&bg);
}

// ───────────────────────────── top level ─────────────────────────────

pub fn render(s: &mut AppState) {
    // Remember what the user typed into the edit form before the widgets go away.
    if let Some(ed) = s.editor.as_mut() {
        capture(ed);
    }
    let (w, h) = s.win.get_size();
    let (w, h) = (w.max(760), h.max(500));
    let inner = w - SIDE;
    s.bar.set_position(0, 0);
    s.bar.set_size(SIDE, h);
    s.search_field.set_position(13, 17);
    s.search_field.set_size(SIDE - 26, 30);
    s.content.set_position(SIDE as i32, 0);
    s.content.set_size(inner, h);
    s.status.set_position((SIDE + 16) as i32, h as i32 - 24);
    s.status.set_size(inner - 32, 18);
    sidebar(s, h);
    s.content.clear();
    if s.client.is_none() {
        offline(s, inner, h);
        return;
    }
    if s.welcome {
        welcome(s, inner, h);
        return;
    }
    match s.nav.clone() {
        Nav::Accounts => accounts_page(s, inner, h),
        Nav::Tools => tools_page(s, inner, h),
        _ => browse(s, inner, h),
    }
}

/// First start: explain the app and ask whether to fill it with sample contacts.
fn welcome(s: &AppState, inner: u32, h: u32) {
    let tc = ui::theme::colors();
    let v = &s.content;
    let cw = 520.min(inner - 48);
    let x = ((inner - cw) / 2) as i32;
    let y = (h as i32 - 380) / 2;
    // A little preview of what the list will look like.
    let colors = [0xFF0A84FF, 0xFFFF375F, 0xFF30D158, 0xFFFF9F0A, 0xFFBF5AF2];
    let ox = (inner as i32 - 5 * 56) / 2;
    for (i, c) in colors.iter().enumerate() {
        let a = art::gradient_circle(64, *c);
        a.set_position(ox + i as i32 * 56, y + if i % 2 == 0 { 0 } else { 16 });
        v.add(&a);
        let ch = ["A", "T", "M", "S", "E"][i];
        let l = text(ch, ox + i as i32 * 56, y + if i % 2 == 0 { 0 } else { 16 } + 16, 64, 24, 0xffffffff, true);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        v.add(&l);
    }
    let t1 = text(t("Welcome to Contacts"), x, y + 110, cw, 28, tc.text, true);
    t1.set_text_align(ui::TEXT_ALIGN_CENTER);
    v.add(&t1);
    paragraph(v, t("One address book for all your apps. Group people, mark favorites, import from files and keep it in sync with your cloud."), x, y + 150, cw, tc.text_secondary, false);
    paragraph(v, t("Do you want to add a few sample contacts to explore the features?"), x, y + 224, cw, tc.text, true);
    pill(v, x + (cw as i32 / 2) - 215, y + 290, 210, t("Add sample contacts"), tc.accent, 0xffffffff, |_| crate::finish_welcome(true));
    pill(v, x + (cw as i32 / 2) + 5, y + 290, 210, t("Start empty"), tc.control_hover, link(), |_| crate::finish_welcome(false));
    let t4 = text(t("Sample contacts are fictional and can be deleted at any time."), x, y + 336, cw, 12, tc.text_disabled, false);
    t4.set_text_align(ui::TEXT_ALIGN_CENTER);
    v.add(&t4);
}

fn offline(s: &AppState, inner: u32, h: u32) {
    let tc = ui::theme::colors();
    let v = &s.content;
    let g = glyph("plug-off", 56, tc.text_disabled);
    g.set_position((inner / 2 - 28) as i32, (h / 2 - 100) as i32);
    v.add(&g);
    let (title, hint) = match s.conn_error {
        Some(libcontacts::Error::Denied) => (
            t("Access to the address book was denied"),
            t("This app is not allowed to use the address book. Check /System/etc/contactsd/acl.conf."),
        ),
        Some(libcontacts::Error::Protocol) => (
            t("The address book service sent an unexpected reply"),
            t("Restart contactsd from the service manager, then try again."),
        ),
        _ => (
            t("The address book service is not running"),
            t("Start contactsd from the service manager, then try again."),
        ),
    };
    let l = text(title, 0, (h / 2 - 28) as i32, inner, 18, tc.text, true);
    l.set_text_align(ui::TEXT_ALIGN_CENTER);
    v.add(&l);
    let l2 = text(hint, 0, (h / 2) as i32, inner, 13, tc.text_secondary, false);
    l2.set_text_align(ui::TEXT_ALIGN_CENTER);
    v.add(&l2);
    pill(v, (inner / 2 - 55) as i32, (h / 2 + 40) as i32, 110, t("Try again"), tc.accent, 0xffffffff, |_| {
        let s = app();
        s.reload();
        s.render();
    });
}

// ───────────────────────────── sidebar ─────────────────────────────

fn nav_item(s: &AppState, y: i32, icon: &str, tint: u32, label: &str, count: Option<u32>, nav: Nav) {
    let tc = ui::theme::colors();
    let selected = s.nav == nav;
    let bar = &s.bar;
    if selected {
        let bg = art::rounded(SIDE - 20, 32, 8, tc.control_hover);
        bg.set_position(10, y);
        bar.add(&bg);
    }
    let g = glyph(icon, 19, tint);
    g.set_position(20, y + 6);
    bar.add(&g);
    let width = SIDE - if count.is_some() { 86 } else { 58 };
    let l = text(&fit(label, selected, 14, width), 46, y + 6, width + 2, 14, if selected { link() } else { tc.text }, selected);
    bar.add(&l);
    if let Some(n) = count {
        let c = text(&format!("{}", n), SIDE as i32 - 44, y + 7, 28, 12, tc.text_secondary, false);
        c.set_text_align(ui::TEXT_ALIGN_RIGHT);
        bar.add(&c);
    }
    let hit = text("", 10, y, SIDE - 20, 12, tc.text, false);
    hit.set_size(SIDE - 20, 32);
    hit.on_click(move |_| crate::go(nav.clone()));
    bar.add(&hit);
}

fn sidebar(s: &mut AppState, h: u32) {
    let tc = ui::theme::colors();
    s.bar.clear();
    let mut y = 60;
    let total = s.all.len() as u32;
    nav_item(s, y, "users", tc.accent, t("All Contacts"), Some(total), Nav::All);
    y += 36;
    let fav = s.all.iter().filter(|c| c.favorite).count() as u32;
    nav_item(s, y, "star", 0xffffd60a, t("Favorites"), Some(fav), Nav::Favorites);
    y += 36;
    let auto = s.all.iter().filter(|c| c.in_group("Auto")).count() as u32;
    if auto > 0 {
        nav_item(s, y, "user-circle", 0xffff9f0a, t("Auto-learned"), Some(auto), Nav::Group(String::from("Auto")));
        y += 36;
    }
    y += 10;
    let header = text(t("Groups"), 22, y, SIDE - 30, 12, tc.text_secondary, true);
    s.bar.add(&header);
    y += 26;
    let groups = s.groups.clone();
    for g in &groups {
        if g.name == "Auto" {
            continue;
        }
        nav_item(s, y, &g.icon, g.color, t(&g.name), Some(g.count), Nav::Group(g.name.clone()));
        y += 34;
        if y > h as i32 - 150 {
            break;
        }
    }
    let add = text(t("New group"), 46, y + 6, SIDE - 56, 13, link(), false);
    add.on_click(|_| crate::new_group());
    let ag = glyph("plus", 16, link());
    ag.set_position(22, y + 7);
    s.bar.add(&ag);
    s.bar.add(&add);
    // Bottom: accounts and tools.
    let by = h as i32 - 112;
    let sep = ui::Divider::new();
    sep.set_position(16, by - 8);
    sep.set_size(SIDE - 32, 1);
    s.bar.add(&sep);
    nav_item(s, by, "cloud", tc.text_secondary, t("Accounts & Sync"), Some((s.accounts.len() + s.cloud_accounts.len()) as u32), Nav::Accounts);
    nav_item(s, by + 36, "arrows-exchange", tc.text_secondary, t("Import & Export"), None, Nav::Tools);
}

// ───────────────────────────── browse ─────────────────────────────

fn browse(s: &mut AppState, inner: u32, h: u32) {
    let tc = ui::theme::colors();
    let v = &s.content;
    let title = match &s.nav {
        Nav::Favorites => String::from(t("Favorites")),
        Nav::Group(g) if g == "Auto" => String::from(t("Auto-learned")),
        Nav::Group(g) => String::from(t(g)),
        _ if !s.search.is_empty() => String::from(t("Search results")),
        _ => String::from(t("All Contacts")),
    };
    let list: Vec<&Contact> = s.visible();
    v.add(&text(&fit(&title, true, 22, LISTW - 110), 22, 14, LISTW - 100, 22, tc.text, true));
    let count = if list.len() == 1 { String::from(t("1 contact")) } else { format!("{} {}", list.len(), t("contacts")) };
    v.add(&text(&count, 22, 44, LISTW - 40, 12, tc.text_secondary, false));
    pill(v, LISTW as i32 - 86, 18, 70, t("New"), tc.accent, 0xffffffff, |_| crate::new_contact());
    let mut top = 74;
    if let Nav::Group(g) = &s.nav {
        if g == "Auto" {
            if !list.is_empty() {
                pill(v, 22, 70, 160, t("Approve all"), tc.accent, 0xffffffff, |_| crate::approve_all());
            }
            top = 112;
        } else {
            group_strip(s, g, 74);
            top = 112;
        }
    }
    // List
    let list_h = h - top as u32 - 28;
    let sv = ui::ScrollView::new();
    sv.set_position(0, top);
    sv.set_size(LISTW, list_h);
    v.add(&sv);
    let selected = s.selected.clone();
    let mut y = 0;
    let mut last_letter = '\0';
    for c in list.iter().take(s.limit) {
        let letter = c.sort_key().chars().next().map(|ch| ch.to_ascii_uppercase()).filter(|ch| ch.is_alphabetic()).unwrap_or('#');
        if letter != last_letter && s.search.is_empty() {
            last_letter = letter;
            let mut b = [0u8; 4];
            sv.add(&text(letter.encode_utf8(&mut b), 24, y + 6, 40, 12, tc.accent, true));
            y += 26;
        }
        let is_sel = selected.as_deref() == Some(c.id.as_str());
        if is_sel {
            let bg = art::rounded(LISTW - 20, 50, 10, tc.control_hover);
            bg.set_position(10, y + 3);
            sv.add(&bg);
        }
        avatar(&sv, c, 20, y + 9, 38);
        sv.add(&text(&fit(&c.display(), true, 14, LISTW - 120), 68, y + 8, LISTW - 110, 14, tc.text, true));
        let sub = if !c.org.is_empty() {
            c.org.clone()
        } else {
            c.primary_email().or(c.primary_phone()).unwrap_or("").into()
        };
        sv.add(&text(&fit(&sub, false, 12, LISTW - 120), 68, y + 29, LISTW - 110, 12, tc.text_secondary, false));
        if c.favorite {
            let st = glyph("star-filled", 14, 0xffffd60a);
            st.set_position(LISTW as i32 - 36, y + 20);
            sv.add(&st);
        }
        if c.in_group("Auto") {
            let b = glyph("user-circle", 14, 0xffff9f0a);
            b.set_position(LISTW as i32 - if c.favorite { 56 } else { 36 }, y + 20);
            sv.add(&b);
        }
        let hit = text("", 10, y + 3, LISTW - 20, 12, tc.text, false);
        hit.set_size(LISTW - 20, 50);
        let id = c.id.clone();
        hit.on_click(move |_| crate::select(&id));
        sv.add(&hit);
        y += ROW;
    }
    if list.len() > s.limit {
        pill(&sv, (LISTW / 2 - 60) as i32, y + 8, 120, t("Show more"), tc.control_hover, link(), |_| {
            let s = app();
            s.limit += PAGE;
            s.render();
        });
    } else if list.is_empty() {
        let l = text(t("No contacts"), 0, 40, LISTW, 14, tc.text_secondary, false);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        sv.add(&l);
    }
    // Divider and detail pane
    let div = ui::Divider::new();
    div.set_position(LISTW as i32, 0);
    div.set_size(1, h - 28);
    v.add(&div);
    let dw = inner - LISTW - 1;
    let pane = ui::ScrollView::new();
    pane.set_position(LISTW as i32 + 1, 0);
    pane.set_size(dw, h - 28);
    v.add(&pane);
    if s.editor.is_some() {
        editor(s, &pane, dw);
    } else if let Some(c) = s.detail.clone() {
        detail(s, &pane, &c, dw);
    } else {
        let g = glyph("user-circle", 64, tc.text_disabled);
        g.set_position((dw / 2 - 32) as i32, (h / 2 - 80) as i32);
        pane.add(&g);
        let l = text(t("No contact selected"), 0, (h / 2 - 4) as i32, dw, 16, tc.text_secondary, false);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        pane.add(&l);
    }
}

const SWATCHES: [u32; 8] = [0xFF0A84FF, 0xFF30D158, 0xFFFF9F0A, 0xFFBF5AF2, 0xFFFF375F, 0xFF64D2FF, 0xFFFFD60A, 0xFFAC8E68];

/// Colour swatches, rename field and delete button of the selected group.
fn group_strip(s: &AppState, name: &str, y: i32) {
    let tc = ui::theme::colors();
    let v = &s.content;
    let current = s.group_color(name);
    for (i, c) in SWATCHES.iter().enumerate() {
        let x = 22 + i as i32 * 24;
        let dot = art::circle(18, *c);
        dot.set_position(x, y + 4);
        v.add(&dot);
        if *c == current {
            let ring = glyph("check", 14, 0xffffffff);
            ring.set_position(x + 2, y + 6);
            v.add(&ring);
        }
        let hit = text("", x, y + 2, 22, 12, tc.text, false);
        hit.set_size(22, 22);
        let (n, color) = (String::from(name), *c);
        let icon = s.groups.iter().find(|g| g.name == name).map(|g| g.icon.clone()).unwrap_or_default();
        hit.on_click(move |_| crate::set_group_color(&n, color, &icon));
        v.add(&hit);
    }
    let rename = ui::TextField::new();
    rename.set_position(22, y + 28);
    rename.set_size(LISTW - 140, 26);
    rename.set_text(name);
    let from = String::from(name);
    rename.on_submit(move |e| {
        let mut b = [0u8; 128];
        let n = ui::Control::from_id(e.id).get_text(&mut b);
        crate::rename_group(&from, core::str::from_utf8(&b[..n as usize]).unwrap_or(""));
    });
    v.add(&rename);
    let n = String::from(name);
    pill(v, LISTW as i32 - 116, y + 26, 100, t("Delete"), tc.control_hover, tc.text, move |_| crate::delete_group(&n)).set_mark(ui::Mark::Delete);
}

// ───────────────────────────── detail ─────────────────────────────

fn section(pane: &ui::ScrollView, x: i32, y: &mut i32, w: u32, title: &str, rows: &[(String, String, bool)]) {
    let tc = ui::theme::colors();
    if rows.is_empty() {
        return;
    }
    pane.add(&text(title, x + 4, *y, w, 12, tc.text_secondary, true));
    *y += 24;
    let heights: Vec<i32> = rows
        .iter()
        .map(|(_, v, _)| 22 + 18 * (v.lines().count().max(1) as i32))
        .collect();
    let total: i32 = heights.iter().sum::<i32>() + 8;
    card(pane, x, *y, w, total as u32);
    let mut ry = *y + 4;
    for (i, ((label, value, copy), hgt)) in rows.iter().zip(&heights).enumerate() {
        if i > 0 {
            let d = ui::Divider::new();
            d.set_position(x + 16, ry);
            d.set_size(w - 32, 1);
            pane.add(&d);
        }
        pane.add(&text(label, x + 16, ry + 6, w - 32, 11, tc.text_secondary, false));
        let shown = if value.lines().count() > 1 { value.clone() } else { fit(value, false, 14, w - 100) };
        let l = text(&shown, x + 16, ry + 22, w - 100, 14, if *copy { link() } else { tc.text }, false);
        l.set_size(w - 100, 18 * value.lines().count().max(1) as u32 + 4);
        if *copy {
            let v = value.clone();
            l.on_click(move |_| crate::copy(&v));
        }
        pane.add(&l);
        ry += hgt;
    }
    *y += total + 22;
}

fn detail(s: &AppState, pane: &ui::ScrollView, c: &Contact, dw: u32) {
    let tc = ui::theme::colors();
    let cw = (dw - 56).min(600);
    let x0 = 28;
    let mut y = 28;
    let photo = if c.photo.is_empty() { None } else { art::photo_circle(&c.photo, 96) };
    match photo {
        Some(p) => {
            p.set_position(x0, y);
            pane.add(&p);
        }
        None => avatar(pane, c, x0, y, 96),
    }
    let tx = x0 + 116;
    let tw = cw - 116;
    pane.add(&text(&fit(&c.display(), true, 26, tw), tx, y + 4, tw, 26, tc.text, true));
    let mut sub = String::new();
    for p in [c.title.as_str(), c.org.as_str()] {
        if !p.is_empty() {
            if !sub.is_empty() {
                sub.push_str("  ·  ");
            }
            sub.push_str(p);
        }
    }
    if !sub.is_empty() {
        pane.add(&text(&fit(&sub, false, 14, tw), tx, y + 40, tw, 14, tc.text_secondary, false));
    }
    // Group chips
    let mut cx = tx;
    let is_auto = c.in_group("Auto");
    if is_auto {
        let lab = t("Auto-learned");
        let gw = ui::measure_text(lab, 1, 11).0 + 22;
        let chip = art::rounded(gw, 22, 11, 0x33ff9f0a);
        chip.set_position(cx, y + 70);
        pane.add(&chip);
        let l = text(lab, cx, y + 71, gw, 11, 0xffff9f0a, true);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        l.set_size(gw, 20);
        pane.add(&l);
        cx += gw as i32 + 6;
    }
    for g in &c.groups {
        if g == "Auto" {
            continue;
        }
        let gw = ui::measure_text(t(g), 1, 11).0 + 22;
        if cx + gw as i32 > x0 + cw as i32 {
            break;
        }
        let col = s.group_color(g);
        let chip = art::rounded(gw, 22, 11, (col & 0x00ffffff) | 0x33000000);
        chip.set_position(cx, y + 70);
        pane.add(&chip);
        let l = text(t(g), cx, y + 71, gw, 11, col | 0xff000000, true);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        l.set_size(gw, 20);
        pane.add(&l);
        cx += gw as i32 + 6;
    }
    y += 124;
    // Actions
    if crate::graph::remote(c) {
        pane.add(&text(t("Microsoft 365 · Read only"), x0, y, cw, 13, tc.text_secondary, true));
    } else {
        pill(pane, x0, y, 96, t("Edit"), tc.accent, 0xffffffff, |_| crate::edit());
        let fav = if c.favorite { t("Unfavorite") } else { t("Favorite") };
        pill(pane, x0 + 106, y, 112, fav, tc.control_hover, link(), |_| crate::toggle_favorite());
        let del = if s.confirm_delete { t("Really delete?") } else { t("Delete") };
        pill(pane, x0 + 228, y, 130, del, if s.confirm_delete { tc.destructive } else { tc.control_hover }, if s.confirm_delete { 0xffffffff } else { tc.text }, |_| crate::delete_selected())
            .set_mark(if s.confirm_delete { ui::Mark::None } else { ui::Mark::Delete });
    }
    y += 56;
    if is_auto {
        pane.add(&text(t("Learned from your mail. Approve it to keep it as a regular contact."), x0 + 4, y, cw, 12, tc.text_secondary, false));
        y += 22;
        pill(pane, x0, y, 120, t("Approve"), 0xff30d158, 0xffffffff, |_| crate::approve_selected());
        y += 46;
    }
    let label = |l: &str| if l.is_empty() { String::from(t("other")) } else { String::from(t(l)) };
    let phones: Vec<_> = c.phones.iter().map(|p| (label(&p.label), p.value.clone(), true)).collect();
    section(pane, x0, &mut y, cw, t("Phone"), &phones);
    let mails: Vec<_> = c.emails.iter().map(|p| (label(&p.label), p.value.clone(), true)).collect();
    section(pane, x0, &mut y, cw, t("E-mail"), &mails);
    let adr: Vec<_> = c.addresses.iter().map(|a| (label(&a.label), a.one_line(), false)).collect();
    section(pane, x0, &mut y, cw, t("Address"), &adr);
    let mut more: Vec<(String, String, bool)> = c.urls.iter().map(|u| (String::from(t("Website")), u.value.clone(), true)).collect();
    if !c.birthday.is_empty() {
        more.push((String::from(t("Birthday")), c.birthday.clone(), false));
    }
    if !c.nickname.is_empty() {
        more.push((String::from(t("Nickname")), c.nickname.clone(), false));
    }
    section(pane, x0, &mut y, cw, t("Details"), &more);
    if !c.notes.is_empty() {
        section(pane, x0, &mut y, cw, t("Notes"), &[(String::from(t("Notes")), c.notes.clone(), false)]);
    }
    if let Some(l) = c.sync.first() {
        let acc = s.accounts.iter().find(|a| a.id == l.account).map(|a| a.name.clone()).unwrap_or_default();
        pane.add(&text(&format!("{} {}", t("Synchronised with"), acc), x0 + 4, y, cw, 11, tc.text_disabled, false));
        y += 24;
    }
    let spacer = ui::View::new();
    spacer.set_position(0, y + 20);
    spacer.set_size(1, 1);
    pane.add(&spacer);
}

// ───────────────────────────── editor ─────────────────────────────

pub fn make_editor(c: Contact, is_new: bool) -> Editor {
    let g = |l: &[Labeled], i: usize| l.get(i).map(|x| x.value.clone()).unwrap_or_default();
    let a = c.addresses.first().cloned().unwrap_or_default();
    let mut vals: Vec<String> = Vec::new();
    for (k, _) in FIELDS {
        vals.push(match k {
            "given" => c.given.clone(),
            "family" => c.family.clone(),
            "nick" => c.nickname.clone(),
            "org" => c.org.clone(),
            "title" => c.title.clone(),
            "email0" => g(&c.emails, 0),
            "email1" => g(&c.emails, 1),
            "email2" => g(&c.emails, 2),
            "phone0" => g(&c.phones, 0),
            "phone1" => g(&c.phones, 1),
            "phone2" => g(&c.phones, 2),
            "street" => a.street.clone(),
            "postal" => a.postal.clone(),
            "city" => a.city.clone(),
            "country" => a.country.clone(),
            "birthday" => c.birthday.clone(),
            _ => c.urls.first().map(|u| u.value.clone()).unwrap_or_default(),
        });
    }
    let lab = |l: &[Labeled], i: usize, d: &str| l.get(i).map(|x| x.label.clone()).filter(|s| !s.is_empty()).unwrap_or(d.into());
    Editor {
        email_labels: alloc::vec![lab(&c.emails, 0, "home"), lab(&c.emails, 1, "work"), lab(&c.emails, 2, "other")],
        phone_labels: alloc::vec![lab(&c.phones, 0, "cell"), lab(&c.phones, 1, "work"), lab(&c.phones, 2, "home")],
        groups: c.groups.clone(),
        notes_val: c.notes.clone(),
        vals,
        widgets: Vec::new(),
        notes: None,
        contact: c,
        is_new,
    }
}

fn read(c: &ui::Control, cap: usize) -> String {
    let mut b = alloc::vec![0u8; cap];
    let n = (c.get_text(&mut b) as usize).min(cap);
    String::from(core::str::from_utf8(&b[..n]).unwrap_or(""))
}

/// Copy the text of live widgets into the editor's value store.
fn capture(ed: &mut Editor) {
    for (i, w) in ed.widgets.iter().enumerate() {
        if i < ed.vals.len() {
            ed.vals[i] = read(w, 512);
        }
    }
    if let Some(n) = &ed.notes {
        ed.notes_val = read(n, 8192);
    }
    ed.widgets.clear();
    ed.notes = None;
}

/// Build the contact described by the form.
pub fn collect(ed: &Editor) -> Contact {
    let mut ed_vals = ed.vals.clone();
    let mut notes = ed.notes_val.clone();
    if !ed.widgets.is_empty() {
        for (i, w) in ed.widgets.iter().enumerate() {
            ed_vals[i] = read(w, 512);
        }
    }
    if let Some(n) = &ed.notes {
        notes = read(n, 8192);
    }
    let v = |k: &str| ed_vals[FIELDS.iter().position(|(x, _)| *x == k).unwrap()].trim().to_owned_string();
    let mut c = ed.contact.clone();
    c.given = v("given");
    c.family = v("family");
    c.nickname = v("nick");
    c.org = v("org");
    c.title = v("title");
    c.birthday = v("birthday");
    c.notes = notes;
    // Typing a new name must not be shadowed by the old display name.
    if c.display_name != ed.contact.display_name || ed.contact.display_name.is_empty() || c.given != ed.contact.given || c.family != ed.contact.family {
        c.display_name = String::new();
    }
    let list = |keys: [&str; 3], labels: &Vec<String>| -> Vec<Labeled> {
        keys.iter()
            .enumerate()
            .filter_map(|(i, k)| {
                let val = v(k);
                (!val.is_empty()).then(|| Labeled { label: labels[i].clone(), value: val, pref: false })
            })
            .collect()
    };
    c.emails = list(["email0", "email1", "email2"], &ed.email_labels);
    c.phones = list(["phone0", "phone1", "phone2"], &ed.phone_labels);
    if let Some(e) = c.emails.first_mut() {
        e.pref = true;
    }
    let mut a = c.addresses.first().cloned().unwrap_or_default();
    a.street = v("street");
    a.postal = v("postal");
    a.city = v("city");
    a.country = v("country");
    if a.label.is_empty() {
        a.label = "home".into();
    }
    let rest: Vec<Address> = c.addresses.iter().skip(1).cloned().collect();
    c.addresses = if a.is_empty() { rest } else { core::iter::once(a).chain(rest).collect() };
    let url = v("url");
    let mut urls: Vec<Labeled> = c.urls.iter().skip(1).cloned().collect();
    if !url.is_empty() {
        urls.insert(0, Labeled::new("", &url));
    }
    c.urls = urls;
    c.groups = ed.groups.clone();
    c
}

trait OwnedStr {
    fn to_owned_string(&self) -> String;
}
impl OwnedStr for str {
    fn to_owned_string(&self) -> String {
        String::from(self)
    }
}

fn editor(s: &mut AppState, pane: &ui::ScrollView, dw: u32) {
    let tc = ui::theme::colors();
    let groups = s.groups.clone();
    let notice = s.notice.clone();
    let Some(ed) = s.editor.as_mut() else { return };
    let cw = (dw - 56).min(600);
    let x0 = 28;
    let mut y = 24;
    pane.add(&text(if ed.is_new { t("New contact") } else { t("Edit contact") }, x0, y, cw, 22, tc.text, true));
    y += 48;
    let lx = x0 + 18;
    let fx = x0 + 130;
    let fw = cw - 130 - 18;
    let rows = FIELDS.len();
    // Two cards: identity and contact data.
    let sections: [(&str, core::ops::Range<usize>); 4] = [
        (t("Name"), 0..5),
        (t("E-mail"), 5..8),
        (t("Phone"), 8..11),
        (t("Address & more"), 11..rows),
    ];
    for (title, range) in sections {
        pane.add(&text(title, x0 + 4, y, cw, 12, tc.text_secondary, true));
        y += 24;
        let n = range.len() as u32;
        card(pane, x0, y, cw, 12 + n * 40);
        let mut ry = y + 8;
        for i in range {
            let (key, label) = FIELDS[i];
            // The e-mail / phone captions double as label switchers (home → work → cell → other).
            let is_mail = key.starts_with("email");
            let is_phone = key.starts_with("phone");
            if is_mail || is_phone {
                let idx = (key.as_bytes()[key.len() - 1] - b'0') as usize;
                let cur = if is_mail { &ed.email_labels[idx] } else { &ed.phone_labels[idx] };
                let l = text(&fit(t(cur.as_str()), false, 12, 100), lx, ry + 8, 100, 12, link(), true);
                l.on_click(move |_| {
                    let s = app();
                    if let Some(ed) = s.editor.as_mut() {
                        capture(ed);
                        let list = if is_mail { &mut ed.email_labels } else { &mut ed.phone_labels };
                        let pos = LABELS.iter().position(|x| *x == list[idx]).unwrap_or(3);
                        list[idx] = String::from(LABELS[(pos + 1) % LABELS.len()]);
                    }
                    s.render();
                });
                pane.add(&l);
            } else {
                pane.add(&text(t(label), lx, ry + 8, 100, 12, tc.text_secondary, false));
            }
            let f = ui::TextField::new();
            f.set_position(fx, ry + 4);
            f.set_size(fw, 28);
            f.set_text(&ed.vals[i]);
            pane.add(&f);
            ed.widgets.push(*f);
            ry += 40;
        }
        y += 12 + n as i32 * 40 + 22;
    }
    pane.add(&text(t("Notes"), x0 + 4, y, cw, 12, tc.text_secondary, true));
    y += 24;
    card(pane, x0, y, cw, 110);
    let notes = ui::TextArea::new();
    notes.set_position(x0 + 10, y + 8);
    notes.set_size(cw - 20, 94);
    notes.set_text(&ed.notes_val);
    pane.add(&notes);
    ed.notes = Some(*notes);
    y += 132;
    // Group toggles
    pane.add(&text(t("Groups"), x0 + 4, y, cw, 12, tc.text_secondary, true));
    y += 24;
    let mut gx = x0;
    for g in groups.iter().filter(|g| g.name != "Auto") {
        let on = ed.groups.iter().any(|x| x.eq_ignore_ascii_case(&g.name));
        let gw = ui::measure_text(t(&g.name), 1, 12).0 + 26;
        if gx + gw as i32 > x0 + cw as i32 {
            gx = x0;
            y += 34;
        }
        let col = g.color | 0xff000000;
        let bg = art::rounded(gw, 26, 13, if on { col } else { tc.control_hover });
        bg.set_position(gx, y);
        pane.add(&bg);
        let l = text(t(&g.name), gx, y + 3, gw, 12, if on { 0xffffffff } else { tc.text }, true);
        l.set_text_align(ui::TEXT_ALIGN_CENTER);
        l.set_size(gw, 22);
        let name = g.name.clone();
        l.on_click(move |_| {
            let s = app();
            if let Some(ed) = s.editor.as_mut() {
                capture(ed);
                if let Some(p) = ed.groups.iter().position(|x| x.eq_ignore_ascii_case(&name)) {
                    ed.groups.remove(p);
                } else {
                    ed.groups.push(name.clone());
                }
            }
            s.render();
        });
        pane.add(&l);
        gx += gw as i32 + 8;
    }
    y += 52;
    if !notice.is_empty() {
        let note = text(&notice, x0, y, cw, 13, tc.text, false);
        note.set_mark(ui::Mark::Error);
        pane.add(&note);
        y += 28;
    }
    pill(pane, x0, y, 110, t("Save"), tc.accent, 0xffffffff, |_| crate::save_edit());
    pill(pane, x0 + 120, y, 110, t("Cancel"), tc.control_hover, tc.text, |_| crate::cancel_edit());
    let spacer = ui::View::new();
    spacer.set_position(0, y + 60);
    spacer.set_size(1, 1);
    pane.add(&spacer);
}

// ───────────────────────────── accounts ─────────────────────────────

fn dot(color: u32) -> ui::ImageView {
    art::circle(10, color)
}

fn accounts_page(s: &mut AppState, inner: u32, h: u32) {
    let tc = ui::theme::colors();
    let sv = ui::ScrollView::new();
    sv.set_position(0, 0);
    sv.set_size(inner, h - 28);
    s.content.add(&sv);
    let cw = (inner - 64).min(680);
    let x0 = 32;
    let mut y = 24;
    sv.add(&text(t("Accounts & Sync"), x0, y, cw, 28, tc.text, true));
    y += 44;
    card(&sv, x0, y, cw, 116);
    let title = match s.cloud_accounts.as_slice() {
        [] => String::from("Microsoft 365"),
        [one] => format!("Microsoft 365 · {}", one.email),
        many => format!("Microsoft 365 · {} {}", many.len(), t("Accounts")),
    };
    sv.add(&text(&fit(&title, true, 16, cw-40), x0+20, y+12, cw-40, 16, tc.text, true));
    let state = if s.cloud_failed && !s.cloud_accounts.is_empty() {
        String::from(t("Contacts could not sync. Check your connection or sign in again."))
    } else if s.cloud_failed {
        String::from(t("Internet Accounts unavailable. Check your connection or sign in again."))
    } else if s.cloud_accounts.is_empty() {
        String::from(t("Enable Contacts in Internet Accounts to see your Microsoft contacts."))
    } else {
        format!("{} {} · {}", s.cloud.len(), t("Contacts"), t("Read only"))
    };
    sv.add(&text(&state, x0+20, y+40, cw-40, 13, tc.text_secondary, false));
    pill(&sv, x0+20, y+74, 164, t("Internet Accounts"), tc.control_hover, link(), |_| libaccounts::manage());
    pill(&sv, x0+196, y+74, 112, t("Sync now"), tc.control_hover, link(), |_| crate::internet::refresh(app(),true));
    y += 134;
    sv.add(&text(t("Keep your address book in sync with CardDAV servers such as Nextcloud, iCloud or Fastmail."), x0, y, cw, 13, tc.text_secondary, false));
    y += 40;
    let now = anyos_std::sys::uptime_ms() / 1000;
    let accounts = s.accounts.clone();
    for a in &accounts {
        card(&sv, x0, y, cw, 112);
        let (color, label) = match a.state.as_str() {
            "ok" => (tc.success, t("Up to date")),
            "syncing" => (tc.accent, t("Synchronising…")),
            "error" => (tc.destructive, t("Error")),
            _ => (tc.text_disabled, t("Waiting")),
        };
        let failed = a.state == "error";
        if !failed {
            let d = dot(color);
            d.set_position(x0 + 20, y + 22);
            sv.add(&d);
        }
        sv.add(&text(&fit(&a.name, true, 16, cw - 200), x0 + if failed { 20 } else { 40 }, y + 14, cw - 200, 16, tc.text, true));
        sv.add(&text(&fit(&format!("{}  ·  {}", a.user, a.url), false, 12, cw - 60), x0 + 20, y + 40, cw - 40, 12, tc.text_secondary, false));
        let when = if a.last_sync == 0 { String::from(t("never")) } else { format!("{} {}", now.saturating_sub(a.last_sync - 1) / 60, t("min ago")) };
        let line = if a.message.is_empty() { format!("{}  ·  {}", label, when) } else { format!("{}  ·  {}  ·  {}", label, a.message, when) };
        let state = text(&fit(&line, false, 12, cw - 62), x0 + 20, y + 60, cw - 40, 12, if failed { tc.text } else { tc.text_secondary }, false);
        state.set_mark(if failed { ui::Mark::Error } else { ui::Mark::None });
        sv.add(&state);
        let cnt = text(&format!("{} {}", a.contacts, t("contacts")), x0 + cw as i32 - 180, y + 16, 160, 12, tc.text_secondary, false);
        cnt.set_text_align(ui::TEXT_ALIGN_RIGHT);
        sv.add(&cnt);
        let id = a.id.clone();
        pill(&sv, x0 + 20, y + 76, 110, t("Sync now"), tc.control_hover, link(), move |_| crate::sync_account(&id));
        let id = a.id.clone();
        let mode = if a.mode == SyncMode::TwoWay { t("Two-way") } else { t("Import only") };
        pill(&sv, x0 + 140, y + 76, 120, mode, tc.control_hover, tc.text, move |_| crate::toggle_mode(&id));
        let id = a.id.clone();
        pill(&sv, x0 + cw as i32 - 130, y + 76, 110, t("Remove"), tc.control_hover, tc.text, move |_| crate::remove_account(&id)).set_mark(ui::Mark::Delete);
        y += 128;
    }
    if accounts.is_empty() {
        let g = glyph("cloud-off", 40, tc.text_disabled);
        g.set_position(x0 + 16, y);
        sv.add(&g);
        sv.add(&text(t("No accounts yet"), x0 + 70, y + 8, cw, 15, tc.text_secondary, false));
        y += 64;
    }
    // New account form
    sv.add(&text(t("Add CardDAV account"), x0 + 4, y, cw, 12, tc.text_secondary, true));
    y += 24;
    card(&sv, x0, y, cw, 12 + 4 * 40 + 96);
    let names = [t("Name"), t("Server address"), t("User"), t("Password")];
    let hints = [t("e.g. Nextcloud"), t("https://cloud.example.org/remote.php/dav"), t("user name or e-mail"), t("app password")];
    let mut ry = y + 8;
    for i in 0..4 {
        sv.add(&text(names[i], x0 + 18, ry + 8, 120, 12, tc.text_secondary, false));
        let f = ui::TextField::new();
        f.set_position(x0 + 150, ry + 4);
        f.set_size(cw - 150 - 18, 28);
        f.set_placeholder(hints[i]);
        f.set_text(&s.form[i]);
        if i == 3 {
            f.set_password_mode(true);
        }
        f.on_text_changed(move |e| {
            app().form[i] = read(&ui::Control::from_id(e.id), 512);
        });
        sv.add(&f);
        ry += 40;
    }
    let cb = ui::Checkbox::new(t("Send changes back to the server (two-way)"));
    cb.set_position(x0 + 18, ry + 6);
    cb.set_size(cw - 40, 24);
    cb.set_state(u32::from(s.form_two_way));
    cb.on_checked_changed(|e| app().form_two_way = e.checked);
    sv.add(&cb);
    ry += 40;
    pill(&sv, x0 + 18, ry + 4, 130, t("Connect"), tc.accent, 0xffffffff, |_| crate::add_account());
    sv.add(&text(t("Only https:// servers. The password is kept in the system keyring."), x0 + 160, ry + 10, cw - 180, 11, tc.text_disabled, false));
    y += 12 + 4 * 40 + 96 + 16;
    if !s.notice.is_empty() {
        sv.add(&text(&s.notice, x0 + 4, y, cw, 13, tc.text_secondary, false));
        y += 28;
    }
    let spacer = ui::View::new();
    spacer.set_position(0, y + 20);
    spacer.set_size(1, 1);
    sv.add(&spacer);
}

// ───────────────────────────── tools ─────────────────────────────

fn tools_page(s: &mut AppState, inner: u32, h: u32) {
    let tc = ui::theme::colors();
    let sv = ui::ScrollView::new();
    sv.set_position(0, 0);
    sv.set_size(inner, h - 28);
    s.content.add(&sv);
    let cw = (inner - 64).min(680);
    let x0 = 32;
    let mut y = 24;
    sv.add(&text(t("Import & Export"), x0, y, cw, 28, tc.text, true));
    y += 54;
    // (icon, title, subtitle, action) — 0/1 import vCard/CSV, 2/3 export vCard/CSV, 4 anyMail JSON.
    let items: [(&str, &str, &str, u8); 5] = [
        ("file-import", t("Import vCard"), t("Contacts from a .vcf file (Thunderbird, iCloud, Google, phones)"), 0),
        ("table-import", t("Import CSV"), t("Google, Outlook and Thunderbird exports; columns are matched by name"), 1),
        ("mail", t("Import anyMail contacts"), t("The contacts.json exported from the anyMail address book"), 4),
        ("file-export", t("Export vCard"), t("All contacts, or the selected group, as a .vcf file"), 2),
        ("table-export", t("Export CSV"), t("For spreadsheets and other address books"), 3),
    ];
    card(&sv, x0, y, cw, 5 * 64 + 8);
    let mut ry = y + 4;
    for (i, (icon, title, sub, act)) in items.iter().enumerate() {
        if i > 0 {
            let d = ui::Divider::new();
            d.set_position(x0 + 70, ry);
            d.set_size(cw - 86, 1);
            sv.add(&d);
        }
        let bg = art::rounded(36, 36, 9, if *act < 2 || *act == 4 { tc.accent } else { 0xff8e8e93 });
        bg.set_position(x0 + 18, ry + 14);
        sv.add(&bg);
        let g = glyph(icon, 20, 0xffffffff);
        g.set_position(x0 + 26, ry + 22);
        sv.add(&g);
        sv.add(&text(title, x0 + 70, ry + 12, cw - 220, 14, tc.text, true));
        sv.add(&text(&fit(sub, false, 12, cw - 240), x0 + 70, ry + 33, cw - 220, 12, tc.text_secondary, false));
        let act = *act;
        pill(&sv, x0 + cw as i32 - 110, ry + 17, 92, if act < 2 || act == 4 { t("Choose…") } else { t("Save…") }, tc.control_hover, link(), move |_| match act {
            0 => crate::import(Format::Vcf),
            1 => crate::import(Format::Csv),
            4 => crate::import_anymail(),
            2 => crate::export(Format::Vcf),
            _ => crate::export(Format::Csv),
        });
        ry += 64;
    }
    y += 5 * 64 + 8 + 22;
    if !s.notice.is_empty() {
        sv.add(&text(&s.notice, x0 + 4, y - 6, cw, 13, tc.text_secondary, false));
        y += 26;
    }
    sv.add(&text(t("Duplicates"), x0 + 4, y, cw, 12, tc.text_secondary, true));
    y += 24;
    pill(&sv, x0, y, 150, t("Find duplicates"), tc.accent, 0xffffffff, |_| crate::find_duplicates());
    y += 46;
    if s.dupes_done && s.dupes.is_empty() {
        sv.add(&text(t("No duplicates found."), x0 + 4, y, cw, 13, tc.text_secondary, false));
        y += 30;
    }
    let name_of = |id: &str| s.all.iter().find(|c| c.id == id).map(|c| c.display()).unwrap_or_default();
    for (a, b) in s.dupes.iter().take(40) {
        card(&sv, x0, y, cw, 48);
        sv.add(&text(&fit(&format!("{}   =   {}", name_of(a), name_of(b)), false, 14, cw - 150), x0 + 18, y + 14, cw - 150, 14, tc.text, false));
        let (ka, kb) = (a.clone(), b.clone());
        pill(&sv, x0 + cw as i32 - 118, y + 9, 100, t("Merge"), tc.control_hover, link(), move |_| crate::merge_pair(&ka, &kb));
        y += 58;
    }
    let spacer = ui::View::new();
    spacer.set_position(0, y + 20);
    spacer.set_size(1, 1);
    sv.add(&spacer);
}
