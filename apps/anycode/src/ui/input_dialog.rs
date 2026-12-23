//! Asks for one line of text.
use alloc::rc::Rc;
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
    let run = Rc::new(move || {
        let mut buf = [0u8; 256];
        let n = ui::Control::from_id(input).get_text(&mut buf) as usize;
        let value = core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").trim();
        ui::Window::from_id(id).destroy();
        accept(value);
    });
    let submit = run.clone();
    field.on_submit(move |_| submit());
    ok.on_click(move |_| run());
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
    field.focus();
    field.select_all();
}
