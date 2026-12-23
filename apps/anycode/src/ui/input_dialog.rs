//! Asks for one line of text.
use alloc::rc::Rc;
use core::cell::Cell;
use libanyui_client as ui;
use ui::Widget;

pub struct Text<'a> {
    pub title: &'a str,
    pub label: &'a str,
    pub value: &'a str,
    /// Label of the button that takes the text.
    pub accept: &'a str,
}

pub fn show(text: Text, accept: impl Fn(&str) + 'static) {
    ask(text, false, move |value| {
        if let Some(value) = value {
            accept(value);
        }
    });
}

/// `done` is called once, with None when the user gave up.
pub fn ask(text: Text, password: bool, done: impl Fn(Option<&str>) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(text.title, -1, -1, 380, 154);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let label = ui::Label::new(text.label);
    label.set_position(20, 18);
    label.set_size(340, 18);
    label.set_text_color(tc.text_secondary);
    content.add(&label);
    let field = ui::TextField::new();
    field.set_position(20, 44);
    field.set_size(340, 32);
    field.set_text(text.value);
    field.set_password_mode(password);
    content.add(&field);

    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, 98);
        button.set_size(98, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(anyos_std::i18n::t("Cancel"), 154, tc.control_bg);
    let ok = button(text.accept, 262, tc.accent);

    let input = field.id();
    let answered = Cell::new(false);
    let done = Rc::new(move |value: Option<&str>| {
        if !answered.replace(true) {
            done(value);
        }
    });
    let closed = done.clone();
    win.on_close(move |_| closed(None));
    let given_up = done.clone();
    let give_up = Rc::new(move || {
        ui::Window::from_id(id).destroy();
        given_up(None);
    });
    let run = Rc::new(move || {
        let mut buf = [0u8; 1024];
        let n = ui::Control::from_id(input).get_text(&mut buf) as usize;
        let value = core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").trim();
        ui::Window::from_id(id).destroy();
        done(Some(value));
    });
    let submit = run.clone();
    field.on_submit(move |_| submit());
    ok.on_click(move |_| run());
    let stop = give_up.clone();
    cancel.on_click(move |_| stop());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            give_up();
        }
    });
    field.focus();
    field.select_all();
}
