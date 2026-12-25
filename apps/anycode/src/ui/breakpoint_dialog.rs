//! When a breakpoint stops the program, and what it writes instead.
use alloc::{format, rc::Rc, string::String};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::gdb::Breakpoint;

const WIDTH: u32 = 460;
const HEIGHT: u32 = 296;

/// `done` gets the changed breakpoint.
pub fn show(old: &Breakpoint, done: impl Fn(Breakpoint) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Breakpoint"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let label = |text: &str, y, color| {
        let label = ui::Label::new(text);
        label.set_position(20, y);
        label.set_size(WIDTH - 40, 18);
        label.set_text_color(color);
        content.add(&label);
        label
    };
    let field = |text: &str, y, width, hint: &str| {
        let field = ui::TextField::new();
        field.set_position(20, y);
        field.set_size(width, 32);
        field.set_text(text);
        field.set_placeholder(hint);
        content.add(&field);
        field
    };
    label(t("Only when this expression is true"), 18, tc.text);
    let condition = field(&old.condition, 40, WIDTH - 40, t("Always"));
    label(t("From this time on"), 84, tc.text);
    let count = if old.hits > 1 { format!("{}", old.hits) } else { String::new() };
    let hits = field(&count, 106, 98, "1");
    label(t("Write this message instead of stopping"), 150, tc.text);
    let message = field(&old.message, 172, WIDTH - 40, t("Example: total is {total}"));
    label(t("Expressions in braces are replaced by their values."), 210, tc.text_secondary).set_font_size(12);

    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, HEIGHT as i32 - 52);
        button.set_size(112, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), WIDTH as i32 - 20 - 112 - 10 - 112, tc.control_bg);
    let ok = button(t("Apply"), WIDTH as i32 - 20 - 112, tc.accent);

    let ids = [condition.id(), hits.id(), message.id()];
    let old = old.clone();
    let accept = Rc::new(move || {
        let [condition, hits, message] = ids.map(text);
        let hits = if hits.is_empty() { Some(0) } else { hits.parse().ok() };
        let Some(hits) = hits else {
            // Not a number: the user can correct it.
            return ui::Control::from_id(ids[1]).focus();
        };
        ui::Window::from_id(id).destroy();
        done(Breakpoint { condition, hits, message, enabled: true, ..old.clone() });
    });
    for field in [&condition, &hits, &message] {
        let accept = accept.clone();
        field.on_submit(move |_| accept());
    }
    ok.on_click(move |_| accept());
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
    condition.focus();
}

fn text(field: u32) -> String {
    let mut buf = [0u8; 1024];
    let n = ui::Control::from_id(field).get_text(&mut buf) as usize;
    // Breakpoints are kept with tabs between their parts.
    String::from_utf8_lossy(&buf[..n.min(buf.len())]).trim().replace('\t', " ")
}
