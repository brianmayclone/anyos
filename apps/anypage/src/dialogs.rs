// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Small windows that ask for something before it is inserted.

use alloc::rc::Rc;
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use libdocument::length::{part, Length, INCH};
use libdocument::{Object, Picture};
use ui::Widget;

use crate::{app, changed};

/// Bytes of a picture that can be inserted.
const LARGEST: usize = 64 << 20;

pub fn text(field: &ui::TextField) -> String {
    let mut buffer = [0u8; 2048];
    let length = field.get_text(&mut buffer) as usize;
    String::from_utf8_lossy(&buffer[..length.min(buffer.len())]).into_owned()
}

pub fn complain(text: &str) {
    // At the start the window stands behind the message before it was filled.
    let a = app();
    if a.pdf.is_none() && core::mem::take(&mut a.inspector.stale) {
        a.inspector.show();
    }
    ui::MessageBox::show(ui::MessageBoxType::Alert, text, None);
}

pub fn picture() {
    let panel = ui::FilePanel { owner: app().win.id(), files: true, kinds: "png,jpg,jpeg,gif,bmp", ..Default::default() };
    let chosen = panel.run().pop();
    app().focus();
    let Some(path) = chosen else { return };
    let data = anyos_std::fs::read_to_vec(&path).unwrap_or_default();
    let known = libtypeset::decode::kind(&data).filter(|_| data.len() <= LARGEST);
    let Some((kind, width, height)) = known else {
        return complain(&tf("{} is no picture that can be inserted.", &[&anyos_std::path::basename(&path)]));
    };
    let a = app();
    let media = a.text.editor.add_media(kind, data);
    // At 96 pixels to the inch, but never wider than the text or as high as the page.
    let (mut w, mut h) = (width as Length * INCH / 96, height as Length * INCH / 96);
    let widest = crate::commands::text_width();
    if w > widest {
        (w, h) = (widest, part(h, w, widest));
    }
    let highest = a.text.layout.pages.get(a.text.page).map_or(INCH * 6, |p| p.text.h * 8 / 10);
    if h > highest {
        (w, h) = (part(w, h, highest), highest);
    }
    a.text.editor.insert_object(Object::Picture(Rc::new(Picture { media, width: w, height: h, ..Default::default() })));
    changed();
}

/// Asks for one line of text. Return and Escape do the same as the buttons.
fn ask(title: &str, caption: &str, value: &str, hint: &str, action: &str, accept: impl Fn(&str) + 'static) {
    const WIDTH: u32 = 460;
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(title, -1, -1, WIDTH, 142, flags);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    let label = ui::Label::new(caption);
    label.set_position(20, 16);
    label.set_size(WIDTH - 40, 20);
    label.set_font_size(13);
    win.add(&label);
    let field = ui::TextField::new();
    field.set_position(20, 40);
    field.set_size(WIDTH - 40, 28);
    field.set_text(value);
    field.set_placeholder(hint);
    win.add(&field);
    let close = move || {
        win.destroy();
        app().focus();
    };
    let finish = Rc::new(move || {
        let value = text(&field);
        close();
        accept(value.trim());
    });
    let mut right = WIDTH as i32 - 20;
    let mut button = |title: &str| {
        let button = ui::Button::new(title);
        let width = (ui::measure_text(title, 0, 13).0 + 32).max(90);
        right -= width as i32;
        button.set_position(right, 92);
        button.set_size(width, 30);
        right -= 10;
        win.add(&button);
        button
    };
    let ok = button(action);
    ui::form::primary(&ok);
    let run = finish.clone();
    ok.on_click(move |_| run());
    button(t("Cancel")).on_click(move |_| close());
    let run = finish.clone();
    field.on_submit(move |_| run());
    win.on_key_down(move |key| match key.keycode {
        ui::KEY_ESCAPE => close(),
        ui::KEY_ENTER => finish(),
        _ => {}
    });
    field.focus();
    field.select_all();
}

pub fn link() {
    let now = app().text.editor.now().link.map_or(String::new(), |l| String::from(&*l));
    ask(t("Link"), t("Link address (URL)"), &now, "https://", t("Apply"), |address| {
        let a = app();
        // Without a selection the address itself becomes the text.
        let inside = a.text.editor.now().link.is_some();
        if a.text.editor.selection().is_empty() && !inside && !address.is_empty() {
            let start = a.text.editor.selection().caret.clone();
            a.text.editor.insert(address);
            let end = a.text.editor.selection().caret.clone();
            a.text.editor.select(libdocument::Selection { anchor: start, caret: end });
        }
        a.text.editor.set_link(Some(address).filter(|a| !a.is_empty()));
        changed();
    });
}
