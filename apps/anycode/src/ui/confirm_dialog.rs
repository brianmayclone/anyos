//! Asks before something is lost.
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

/// `title` is the question, `detail` what happens, `accept` the button.
pub fn show(window: &str, title: &str, detail: &str, accept: &str, done: impl Fn() + 'static) {
    open(window, title, detail, accept, ui::theme::colors().destructive, done);
}

/// The same for something that is not lost but gained.
pub fn ask(window: &str, title: &str, detail: &str, accept: &str, done: impl Fn() + 'static) {
    open(window, title, detail, accept, ui::theme::colors().accent, done);
}

fn open(window: &str, title: &str, detail: &str, accept: &str, color: u32, done: impl Fn() + 'static) {
    let tc = ui::theme::colors();
    // Words do not fill the lines completely.
    let lines = (ui::measure_text(detail, 0, 13).0 / 350 + 1).min(6);
    let more = (lines - 1) * 18;
    let win = ui::Window::new(window, -1, -1, 428, 148 + more);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(tc.editor_bg);
    win.add(&panel);
    let label = |text: &str, y, height| {
        let label = ui::Label::new(text);
        label.set_position(20, y);
        label.set_size(388, height);
        panel.add(&label);
        label
    };
    let title = label(title, 18, 26);
    title.set_font_size(17);
    title.set_text_color(tc.text);
    label(detail, 50, 24 + more).set_text_color(tc.text_secondary);
    let button = |label: &str, x, color| {
        let button = ui::Button::new(label);
        button.set_color(color);
        button.set_position(x, 96 + more as i32);
        button.set_size(124, 32);
        panel.add(&button);
        button
    };
    let cancel = button(t("Cancel"), 150, tc.control_bg);
    let accept = button(accept, 284, color);
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    let confirm = alloc::rc::Rc::new(move || {
        ui::Window::from_id(id).destroy();
        done();
    });
    // What cannot be undone needs a click.
    let enter = (color != tc.destructive).then(|| confirm.clone());
    win.on_key_down(move |e| match e.keycode {
        ui::KEY_ESCAPE => ui::Window::from_id(id).destroy(),
        ui::KEY_ENTER => {
            if let Some(confirm) = &enter {
                confirm();
            }
        }
        _ => {}
    });
    accept.on_click(move |_| confirm());
}
