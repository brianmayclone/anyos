//! The word of thanks below the version, and the small window it opens.

use core::cell::Cell;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libanyui_client::Widget;

const ROW_H: u32 = 24;
const LINE_W: u32 = 96;
const CARD_W: u32 = 340;
const CARD_H: u32 = 200;
const MARGIN: u32 = 28;
/// So many clicks open the small window.
const CLICKS: u32 = 5;

/// Adds the line to the About window `owner`. It looks like the version above it.
pub fn add(owner: &ui::Window, root: &ui::View, width: u32) {
    let tc = ui::theme::colors();
    let row = ui::View::new();
    row.set_dock(ui::DOCK_TOP);
    row.set_size(width, ROW_H);
    row.set_margin(0, 2, 0, 0);

    // A button and not a label, so that the Tab key reaches it.
    let line = ui::PlainButton::new(t("Thank you."));
    line.set_position((width.saturating_sub(LINE_W) / 2) as i32, 0);
    line.set_size(LINE_W, ROW_H);
    line.set_font_size(13);
    line.set_text_color(tc.text_secondary);
    line.set_style(ui::STYLE_HOVER_BG, tc.window_bg);
    line.set_style(ui::STYLE_ACTIVE_BG, tc.window_bg);
    let owner = *owner;
    let clicks = Cell::new(0);
    line.on_click(move |_| {
        clicks.set((clicks.get() + 1) % CLICKS);
        if clicks.get() == 0 {
            open(&owner);
        }
    });
    row.add(&line);
    root.add(&row);
}

fn open(owner: &ui::Window) {
    let tc = ui::theme::colors();
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags("anyOS", -1, -1, CARD_W, CARD_H, flags);
    // Not modal: a click beside the window has to arrive to close it.
    win.keep_above(owner);

    let root = ui::View::new();
    root.set_dock(ui::DOCK_FILL);
    root.set_color(tc.window_bg);
    win.add(&root);

    let heading = centered(t("For Andreas"), 20, 24);
    heading.set_font(1); // Inter Bold
    heading.set_font_size(15);
    root.add(&heading);

    let text = centered(
        t("My dad showed me what can be done with computers, and awakened in me what anyOS grew out of. Thank you, Dad."),
        50,
        84,
    );
    text.set_font_size(13);
    root.add(&text);

    let ok = ui::Button::new("OK");
    ok.set_position((CARD_W / 2 - 40) as i32, CARD_H as i32 - 48);
    ok.set_size(80, 30);
    ok.on_click(move |_| win.destroy());
    root.add(&ok);

    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            win.destroy();
        }
    });
    win.on_blur(move |_| win.destroy());
    win.on_close(move |_| win.destroy());
}

fn centered(text: &str, y: i32, height: u32) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_position(MARGIN as i32, y);
    label.set_size(CARD_W - 2 * MARGIN, height);
    label.set_text_color(ui::theme::colors().text);
    label.set_text_align(ui::TEXT_ALIGN_CENTER);
    label
}
