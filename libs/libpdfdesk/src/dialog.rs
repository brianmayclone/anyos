//! A small window with a question, in front of the window it belongs to.
use libanyui_client as ui;
use ui::Widget;

pub fn window(owner: &ui::Window, title: &str, w: u32, h: u32) -> (ui::Window, ui::View) {
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(title, -1, -1, w, h, flags);
    win.set_modal(owner);
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(ui::theme::colors().window_bg);
    win.add(&panel);
    (win, panel)
}
pub fn label(panel: &ui::View, text: &str, y: i32, w: u32, size: u32, color: u32) {
    let label = ui::Label::new(text);
    label.set_position(20, y);
    label.set_size(w, 24);
    label.set_font_size(size);
    label.set_text_color(color);
    panel.add(&label);
}
pub fn button(panel: &ui::View, text: &str, x: i32, y: i32, color: u32) -> ui::Button {
    let button = ui::Button::new(text);
    button.set_position(x, y);
    button.set_size(124, 32);
    button.set_color(color);
    panel.add(&button);
    button
}
