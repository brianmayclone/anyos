//! Asks for one entry of a list.
use libanyui_client as ui;
use ui::Widget;

pub fn show(title: &str, label: &str, items: &[&str], accept_label: &str, accept: impl Fn(usize) + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(title, -1, -1, 380, 154);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let caption = ui::Label::new(label);
    caption.set_position(20, 18);
    caption.set_size(340, 18);
    caption.set_text_color(tc.text_secondary);
    content.add(&caption);
    let list = ui::DropDown::new(&items.join("|"));
    list.set_position(20, 44);
    list.set_size(340, 32);
    content.add(&list);

    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, 98);
        button.set_size(98, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(anyos_std::i18n::t("Cancel"), 154, tc.control_bg);
    let ok = button(accept_label, 262, tc.accent);
    let list = list.id();
    let submit = alloc::rc::Rc::new(move || {
        let index = ui::Control::from_id(list).get_state() as usize;
        ui::Window::from_id(id).destroy();
        accept(index);
    });
    let enter = submit.clone();
    ok.on_click(move |_| submit());
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        match e.keycode {
            ui::KEY_ESCAPE => ui::Window::from_id(id).destroy(),
            ui::KEY_ENTER => enter(),
            _ => {}
        }
    });
}
