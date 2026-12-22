//! Asks for the new name of a symbol.
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

pub fn show(current: &str, accept: impl Fn(&str) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Rename"), -1, -1, 380, 154);
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let label = ui::Label::new(&tf("New name for {}", &[&current]));
    label.set_position(20, 18);
    label.set_size(340, 18);
    label.set_text_color(tc.text_secondary);
    content.add(&label);
    let field = ui::TextField::new();
    field.set_position(20, 44);
    field.set_size(340, 32);
    field.set_text(current);
    content.add(&field);

    let cancel = ui::Button::new(t("Cancel"));
    cancel.set_position(154, 98);
    cancel.set_size(98, 32);
    cancel.set_color(tc.control_bg);
    content.add(&cancel);
    let ok = ui::Button::new(t("Rename"));
    ok.set_position(262, 98);
    ok.set_size(98, 32);
    ok.set_color(tc.accent);
    content.add(&ok);

    let old = String::from(current);
    let input = field.id();
    let run = alloc::rc::Rc::new(move || {
        let mut buf = [0u8; 256];
        let n = ui::Control::from_id(input).get_text(&mut buf) as usize;
        let name = core::str::from_utf8(&buf[..n.min(buf.len())])
            .unwrap_or("")
            .trim();
        ui::Window::from_id(id).destroy();
        if !name.is_empty() && name != old {
            accept(name);
        }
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
