//! Asks who writes the changes, which Git keeps with every commit.
use alloc::rc::Rc;
use alloc::string::String;
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

/// `accept` gets the name and the email address, neither is empty.
pub fn show(name: &str, email: &str, accept: impl Fn(&str, &str) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Your Name in Commits"), -1, -1, 420, 208);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let label = |text: &str, x, y, width| {
        let label = ui::Label::new(text);
        label.set_position(x, y);
        label.set_size(width, 18);
        label.set_text_color(tc.text_secondary);
        content.add(&label);
    };
    label(t("Everyone who gets the project can see both."), 20, 18, 380);
    let field = |text: &str, y, value: &str| {
        label(text, 20, y + 7, 80);
        let field = ui::TextField::new();
        field.set_position(104, y);
        field.set_size(296, 32);
        field.set_text(value);
        content.add(&field);
        field
    };
    let name = field(t("Name"), 50, name);
    let email = field(t("Email"), 94, email);

    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, 152);
        button.set_size(98, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), 194, tc.control_bg);
    let ok = button(t("Commit"), 302, tc.accent);

    let fields = [name.id(), email.id()];
    let run = Rc::new(move || {
        let values = fields.map(|field| {
            let mut buf = [0u8; 256];
            let n = ui::Control::from_id(field).get_text(&mut buf) as usize;
            String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").trim())
        });
        if let Some(empty) = values.iter().position(|v| v.is_empty()) {
            ui::Control::from_id(fields[empty]).focus();
            return;
        }
        ui::Window::from_id(id).destroy();
        accept(&values[0], &values[1]);
    });
    for field in [&name, &email] {
        let submit = run.clone();
        field.on_submit(move |_| submit());
    }
    ok.on_click(move |_| run());
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
    name.focus();
}
