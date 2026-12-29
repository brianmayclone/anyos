// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! The small window to add a site or to give a tile another name.

use super::{changed, now, sites};
use alloc::{rc::Rc, string::String};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

pub(super) fn add() {
    open(t("Add Site"), t("Add"), None);
}

pub(super) fn rename(url: String) {
    open(t("Rename"), t("Rename"), Some(url));
}

fn open(title: &str, action: &str, renamed: Option<String>) {
    let adding = renamed.is_none();
    let win = ui::Window::new(title, -1, -1, 440, if adding { 172 } else { 134 });
    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_BOTTOM);
    bar.set_size(440, 50);
    win.add(&bar);
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    win.add(&panel);

    let line = |text: &str, y: i32| {
        let label = ui::Label::new(text);
        label.set_position(16, y + 6);
        label.set_size(88, 20);
        panel.add(&label);
        let field = ui::TextField::new();
        field.set_position(108, y);
        field.set_size(316, 28);
        panel.add(&field);
        field
    };
    let address = adding.then(|| line(t("Address:"), 16));
    let name = line(t("Name:"), if adding { 54 } else { 16 });
    if let Some(url) = &renamed {
        let tiles = sites().tiles(now());
        name.set_text(tiles.iter().find(|site| site.url == *url).map_or("", |site| site.name()));
    }

    let ok = ui::Button::new(action);
    ok.set_position(314, 8);
    ok.set_size(110, 32);
    ui::form::primary(&ok);
    bar.add(&ok);
    let cancel = ui::Button::new(t("Cancel"));
    cancel.set_position(194, 8);
    cancel.set_size(110, 32);
    bar.add(&cancel);

    let window = win.id();
    let first = address.as_ref().map_or(name.id(), |field| field.id());
    let (name, address) = (Rc::new(name), address.map(Rc::new));
    let fields = [Some(name.clone()), address.clone()];
    let done = Rc::new(move || {
        let title = crate::config::get_field_text(&name);
        match (&renamed, &address) {
            (Some(url), _) => sites().rename(url, &title),
            (None, Some(field)) => {
                let typed = crate::config::get_field_text(field);
                let crate::address::Entry::Address { url, .. } = crate::address::read(&typed) else {
                    field.focus();
                    return;
                };
                sites().add(&url, &title, now());
            }
            _ => {}
        }
        changed();
        ui::Window::from_id(window).destroy();
    });
    for field in fields.into_iter().flatten() {
        let done = done.clone();
        field.on_submit(move |_| done());
    }
    ok.on_click(move |_| done());
    cancel.on_click(move |_| ui::Window::from_id(window).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(window).destroy();
        }
    });
    ui::Control::from_id(first).focus();
}
