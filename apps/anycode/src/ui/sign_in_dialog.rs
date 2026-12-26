//! Asks for the name and the password of a server with repositories.
use alloc::rc::Rc;
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

const WIDTH: u32 = 440;
const FIELD: i32 = 136;

/// `above` waits for it. `open` says that others can read what is sent, `again` that the last
/// sign-in was wrong. `accept` gets the name, the password and whether to keep
/// both.
pub fn show(above: &ui::Window, host: &str, open: bool, name: &str, again: bool, accept: impl Fn(&str, &str, bool) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(&tf("Sign In to {}", &[&host]), -1, -1, WIDTH, 278);
    win.set_modal(above);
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
    let first = if again { "The name or the password was not accepted." } else { "The server wants to know who you are." };
    label(t(first), 20, 18, WIDTH - 40);
    label(t("Many servers want an access token as the password."), 20, 38, WIDTH - 40);

    let place = |field: &ui::TextField, text: &str, y| {
        label(text, 20, y + 7, FIELD as u32 - 28);
        field.set_position(FIELD, y);
        field.set_size(WIDTH - FIELD as u32 - 20, 32);
        content.add(field);
    };
    let user = ui::TextField::new();
    user.set_text(name);
    place(&user, t("Username"), 72);
    let password = ui::TextField::new();
    password.set_password_mode(true);
    place(&password, t("Password"), 114);

    let keep = ui::Checkbox::new(t("Keep in the keyring"));
    keep.set_position(FIELD, 156);
    keep.set_size(WIDTH - FIELD as u32 - 20, 24);
    keep.set_state(1);
    content.add(&keep);
    if open {
        if let Some(icon) = ui::Icon::system("alert-triangle", ui::IconType::Outline, tc.text_secondary, 16) {
            let image = ui::ImageView::new(16, 16);
            image.set_position(20, 191);
            image.set_size(16, 16);
            image.set_pixels(&icon.pixels, icon.width, icon.height);
            content.add(&image);
        }
        label(t("Not encrypted: others may read the password."), 44, 190, WIDTH - 64);
    }

    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, 226);
        button.set_size(98, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), WIDTH as i32 - 226, tc.control_bg);
    let ok = button(t("Sign In"), WIDTH as i32 - 118, tc.accent);

    let (fields, keep) = ([user.id(), password.id()], keep.id());
    let run = Rc::new(move || {
        let values = fields.map(|field| {
            let mut buf = [0u8; 1024];
            let n = ui::Control::from_id(field).get_text(&mut buf) as usize;
            String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
        });
        // Each goes to Git as one line.
        if let Some(wrong) = values.iter().position(|v| v.trim().is_empty() || v.contains(['\n', '\r'])) {
            ui::Control::from_id(fields[wrong]).focus();
            return;
        }
        let keep = ui::Control::from_id(keep).get_state() != 0;
        ui::Window::from_id(id).destroy();
        accept(values[0].trim(), &values[1], keep);
    });
    for field in [&user, &password] {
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
    if name.is_empty() { user.focus() } else { password.focus() }
}
