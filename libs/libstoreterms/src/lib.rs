//! Terms of use of the App Store. The Store asks for them once per user and
//! edition, Settings shows them again. A file in `text` holds one language: `# `
//! starts the title, `## ` a heading, every other line is a paragraph.
#![no_std]

extern crate alloc;

use alloc::{format, string::String};
use anyos_std::i18n::{self, t};
use libanyui_client as ui;
use ui::Widget;

/// Counts up when the meaning of the terms changes. Everybody is asked again
/// then. A correction of the wording keeps the number.
pub const EDITION: i64 = 1;

const KEY: &str = "store_terms";

fn file() -> &'static str {
    match i18n::lang() {
        "de" => include_str!("../text/de.md"),
        "es" => include_str!("../text/es.md"),
        "fr" => include_str!("../text/fr.md"),
        "gsw" => include_str!("../text/gsw.md"),
        "it" => include_str!("../text/it.md"),
        "pl" => include_str!("../text/pl.md"),
        _ => include_str!("../text/en.md"),
    }
}

pub fn title() -> &'static str {
    let first = file().lines().next().unwrap_or("");
    first.strip_prefix("# ").unwrap_or(first)
}

/// The terms without their title. Headings stand out from the paragraphs.
fn html() -> String {
    let mut out = String::new();
    let lines = file().lines().skip(1).map(str::trim).filter(|line| !line.is_empty());
    for (count, line) in lines.enumerate() {
        let (tag, text) = match line.strip_prefix("## ") {
            Some(heading) => {
                out.push_str("<p><br></p>");
                ("h3", heading)
            }
            None => ("p", line),
        };
        out.push_str(&format!("<{tag}>"));
        for sign in text.chars() {
            match sign {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                _ => out.push(sign),
            }
        }
        out.push_str(&format!("</{tag}>"));
        // The first line only tells the edition.
        if count == 0 {
            out.push_str("<p><br></p>");
        }
    }
    out
}

/// Whether this user has accepted the current edition.
pub fn accepted() -> bool {
    libconf_schema::profile("store").read_i64(KEY).is_some_and(|edition| edition >= EDITION)
}

/// Whether the answer was stored. Without it the Store asks again next time.
pub fn accept() -> bool {
    libconf_schema::profile("store").write_i64(KEY, EDITION).is_ok()
}

/// The terms, to read and scroll. The caller gives place and size.
pub fn reader() -> ui::RichTextEditor {
    let text = ui::RichTextEditor::new();
    text.set_html(&html());
    text.set_read_only(true);
    text.caret_to_start();
    text
}

/// Opens the terms in a window of their own, only to read them.
pub fn show(owner: &ui::Window) {
    let (_, _, screen_w, screen_h) = ui::work_area();
    let w = screen_w.saturating_sub(34).clamp(300, 620);
    let h = screen_h.saturating_sub(55).clamp(220, 480);
    let win = ui::Window::new_with_flags(
        title(),
        -1,
        -1,
        w,
        h,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_modal(owner);
    let area = reader();
    area.set_position(20, 16);
    area.set_size(w - 40, h - 80);
    win.add(&area);
    let close = ui::Button::new(t("Close"));
    close.set_position(w as i32 - 120, h as i32 - 48);
    close.set_size(100, 32);
    win.add(&close);
    let id = win.id();
    close.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |event| {
        if event.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
    area.focus();
}
