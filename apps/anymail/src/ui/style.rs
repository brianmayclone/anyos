// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Shared building blocks of the modern look: rounded shapes, pills, glyphs.

use alloc::vec::Vec;
use libanyui_client as anyui;
use libanyui_client::Widget;

fn round(color: u32, x: u32, y: u32, w: u32, h: u32, r: u32) -> u32 {
    let dx = r.saturating_sub(x.min(w - x - 1));
    let dy = r.saturating_sub(y.min(h - y - 1));
    if dx == 0 || dy == 0 {
        return color;
    }
    let edge = (r * r + r).saturating_sub(dx * dx + dy * dy);
    let alpha = (edge * 255 / (2 * r)).min(255);
    color & 0xffffff | alpha << 24
}

/// A filled rounded rectangle as an image.
pub(crate) fn rounded(w: u32, h: u32, r: u32, color: u32) -> anyui::ImageView {
    let pixels: Vec<u32> = (0..w * h).map(|i| round(color, i % w, i / w, w, h, r)).collect();
    let image = anyui::ImageView::new(w, h);
    image.set_pixels(&pixels, w, h);
    image.set_scale_mode(anyui::SCALE_STRETCH);
    image
}

/// A transparent label (used on top of shapes).
pub(crate) fn text(s: &str, x: i32, y: i32, w: u32, size: u32, color: u32, bold: bool) -> anyui::Label {
    let l = anyui::Label::new(s);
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

/// A rounded button: shape plus centred caption, click on the caption.
pub(crate) fn pill(
    parent: &anyui::View,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    caption: &str,
    bg: u32,
    fg: u32,
    click: impl FnMut(&anyui::ClickEvent) + 'static,
) {
    let shape = rounded(w, h, h / 2, bg);
    shape.set_position(x, y);
    parent.add(&shape);
    let label = text(caption, x, y, w, 13, fg, true);
    label.set_size(w, h);
    label.set_text_align(anyui::TEXT_ALIGN_CENTER);
    label.on_click(click);
    parent.add(&label);
}

/// Tree-node icon from the system icon set (silently skipped if unknown).
pub(crate) fn tree_icon(tree: &anyui::TreeView, node: u32, glyph: &str, color: u32) {
    if let Some(icon) = anyui::Icon::system(glyph, anyui::IconType::Outline, color, 16) {
        tree.set_node_icon(node, &icon.pixels, 16, 16);
    }
}

/// Glyph for a mail folder.
pub(crate) fn folder_glyph(name: &str) -> &'static str {
    match name {
        "INBOX" => "inbox",
        "Sent" => "send",
        "Drafts" => "pencil",
        "Archive" => "archive",
        "Trash" => "trash",
        "Spam" => "mail-x",
        _ => "folder",
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Primary,
    Secondary,
    Danger,
}

/// Rounded button. Add it once; behaves like a flat App-Store style pill.
#[derive(Clone, Copy)]
pub(crate) struct Pill {
    shape: anyui::ImageView,
    label: anyui::Label,
}

/// The width a pill needs for its caption, at least `min`.
pub(crate) fn pill_width(caption: &str, min: u32) -> u32 {
    (anyui::measure_text(caption, 1, 13).0 + 28).max(min)
}

impl Pill {
    pub(crate) fn new(
        parent: &anyui::Container,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        caption: &str,
        kind: Kind,
    ) -> Pill {
        let tc = anyui::theme::colors();
        let (bg, fg) = match kind {
            Kind::Primary => (tc.accent, 0xffffffff),
            Kind::Secondary => (tc.control_bg, tc.text),
            Kind::Danger => (tc.destructive, 0xffffffff),
        };
        let shape = rounded(w, h, (h / 2).min(16), bg);
        shape.set_position(x, y);
        parent.add(&shape);
        // Some languages need more room than a fixed row of buttons offers.
        let size = [13, 12, 11].into_iter().find(|&s| anyui::measure_text(caption, 1, s).0 + 12 <= w).unwrap_or(11);
        let label = text(caption, x, y, w, size as u32, fg, true);
        label.set_size(w, h);
        label.set_text_align(anyui::TEXT_ALIGN_CENTER);
        parent.add(&label);
        Pill { shape, label }
    }

    pub(crate) fn on_click(&self, f: impl FnMut(&anyui::ClickEvent) + 'static) {
        self.label.on_click(f);
    }

    /// Control ids of the shape and the caption (to remove them again).
    pub(crate) fn ids(&self) -> [u32; 2] {
        [self.shape.id(), self.label.id()]
    }

    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.label.set_text_color(if enabled { 0xffffffff } else { anyui::theme::colors().text_disabled });
        self.label.set_enabled(enabled);
    }

    pub(crate) fn set_visible(&self, visible: bool) {
        self.shape.set_visible(visible);
        self.label.set_visible(visible);
    }

    pub(crate) fn set_text(&self, caption: &str) {
        self.label.set_text(caption);
    }
}

/// Page title.
pub(crate) fn title(parent: &anyui::Container, s: &str, x: i32, y: i32, w: u32) -> anyui::Label {
    let l = text(s, x, y, w, 20, anyui::theme::colors().text, true);
    parent.add(&l);
    l
}

/// Section heading.
pub(crate) fn heading(parent: &anyui::Container, s: &str, x: i32, y: i32, w: u32) -> anyui::Label {
    let l = text(s, x, y, w, 13, anyui::theme::colors().text, true);
    parent.add(&l);
    l
}

/// Secondary explanatory text.
pub(crate) fn note(parent: &anyui::Container, s: &str, x: i32, y: i32, w: u32) -> anyui::Label {
    let l = text(s, x, y, w, 12, anyui::theme::colors().text_secondary, false);
    parent.add(&l);
    l
}

/// Rounded surface behind a group of controls (add it before the controls).
pub(crate) fn card(parent: &anyui::Container, x: i32, y: i32, w: u32, h: u32) {
    let c = rounded(w, h, 12, anyui::theme::colors().card_bg);
    c.set_position(x, y);
    parent.add(&c);
}

/// Full-height sidebar surface.
pub(crate) fn side_surface(parent: &anyui::Container, w: u32) {
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_LEFT);
    v.set_size(w, 400);
    v.set_color(anyui::theme::colors().sidebar_bg);
    parent.add(&v);
}

/// Sidebar navigation with a rounded highlight, like the App Store.
#[derive(Clone)]
pub(crate) struct Nav {
    bgs: alloc::rc::Rc<Vec<anyui::ImageView>>,
    labels: alloc::rc::Rc<Vec<anyui::Label>>,
}

impl Nav {
    pub(crate) fn new(
        parent: &anyui::Container,
        x: i32,
        y: i32,
        w: u32,
        items: &[(&str, &str)],
        on_select: impl Fn(usize) + 'static,
    ) -> Nav {
        let tc = anyui::theme::colors();
        let cb: alloc::rc::Rc<dyn Fn(usize)> = alloc::rc::Rc::new(on_select);
        let mut bgs = Vec::new();
        let mut labels = Vec::new();
        for (i, (glyph, name)) in items.iter().enumerate() {
            let yy = y + i as i32 * 36;
            let bg = rounded(w, 32, 8, tc.control_hover);
            bg.set_position(x, yy);
            bg.set_visible(false);
            parent.add(&bg);
            let icon = anyui::ImageView::new(18, 18);
            icon.set_system_icon(glyph, anyui::IconType::Outline, tc.accent, 18);
            icon.set_position(x + 10, yy + 7);
            parent.add(&icon);
            let label = text(name, x + 38, yy + 6, w - 44, 13, tc.text, false);
            label.set_size(w - 44, 22);
            parent.add(&label);
            // Click target over the whole row.
            let hit = text("", x, yy, w, 13, tc.text, false);
            hit.set_size(w, 32);
            let cb = cb.clone();
            hit.on_click(move |_| cb(i));
            parent.add(&hit);
            bgs.push(bg);
            labels.push(label);
        }
        Nav { bgs: alloc::rc::Rc::new(bgs), labels: alloc::rc::Rc::new(labels) }
    }

    pub(crate) fn select(&self, index: usize) {
        for (i, (bg, l)) in self.bgs.iter().zip(self.labels.iter()).enumerate() {
            bg.set_visible(i == index);
            l.set_font(u32::from(i == index));
        }
    }
}

/// Low-emphasis selection for the reading list and categories.
pub(crate) fn selection() -> u32 {
    if anyui::theme::is_light() { 0xffe2f0ff } else { 0xff263f59 }
}
