// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The window with the templates, for a new presentation.

use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libslides::{templates, Deck, Text};

use crate::{app, files, paint};

const WIDTH: u32 = 700;
const HEAD: u32 = 52;
const FOOT: u32 = 56;

/// The first slide of a template with its name on it.
fn sample(number: usize) -> Deck {
    let mut deck = templates::deck(number);
    if let Some(slide) = deck.slides.first_mut() {
        let texts = [t(templates::NAMES[number]), t("Title and text")];
        for (shape, words) in alloc::rc::Rc::make_mut(slide).shapes.iter_mut().zip(texts) {
            if let Some(text) = &mut alloc::rc::Rc::make_mut(shape).text {
                text.blocks = Text::new(words).blocks;
            }
        }
    }
    deck
}

/// A tile is less wide than a slide and would cut off its sides. The first and the last
/// line of pixels go on above and below instead.
fn taller(w: usize, h: usize, pixels: &[u32]) -> (usize, Vec<u32>) {
    let more = (w * 5 / 8).saturating_sub(h) / 2;
    let line = |y: usize| &pixels[y * w..][..w];
    (h + 2 * more, [line(0).repeat(more), pixels.to_vec(), line(h - 1).repeat(more)].concat())
}

/// `asked`: the user wants a new presentation, and changes of the old one are saved first.
pub fn choose(asked: bool) {
    if asked {
        return files::unless_unsaved(|| choose(false));
    }
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let grid = ui::TileGrid::new();
    let menu = ui::ContextMenu::new("");
    grid.set_tiles(templates::NAMES.iter().map(|name| (t(name), false)), &menu, false);
    let room = grid.full_height(WIDTH - 32).clamp(200, 460);
    let win = ui::Window::new_with_flags(t("New Presentation"), -1, -1, WIDTH, HEAD + room + FOOT, flags);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    let title = ui::Label::new(t("Choose a template"));
    title.set_position(20, 18);
    title.set_size(WIDTH - 40, 24);
    title.set_font_size(17);
    title.set_text_color(tc.text);
    win.add(&title);
    grid.set_position(16, HEAD as i32);
    grid.set_size(WIDTH - 32, room);
    win.add(&grid);
    win.add(&menu);
    for number in 0..templates::NAMES.len() {
        let (w, h, pixels) = paint::fitted(&sample(number), 0, &mut app().supply, 448, 252, false, &|_| false);
        let (h, pixels) = taller(w, h, &pixels);
        grid.set_picture(number, &pixels, w as u32, h as u32, ui::TilePicture::View);
    }
    let close = move || {
        win.destroy();
        app().focus();
    };
    grid.on_open(move |e| {
        let number = e.index as usize;
        if number < templates::NAMES.len() {
            close();
            files::open_new(templates::deck(number));
        }
    });
    let button = |title: &str| {
        let button = ui::Button::new(title);
        button.set_size((ui::measure_text(title, 0, 13).0 + 32).max(90), 30);
        win.add(&button);
        button
    };
    let y = (HEAD + room + 12) as i32;
    let open = button(t("Open..."));
    open.set_position(20, y);
    open.on_click(move |_| {
        close();
        files::choose();
    });
    let cancel = button(t("Cancel"));
    cancel.set_position(WIDTH as i32 - 20 - cancel.get_size().0 as i32, y);
    cancel.on_click(move |_| close());
    win.on_key_down(move |key| {
        if key.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    grid.focus();
}
