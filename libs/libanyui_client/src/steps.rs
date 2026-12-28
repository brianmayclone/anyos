//! Small windows that lead through one task, such as an installation: a
//! picture with a title, some text, and the buttons below.
use crate::{theme, Button, ClickEvent, Icon, IconType, ImageView, Label, View, Window};
use crate::{DOCK_FILL, SCALE_FIT, WIN_FLAG_NOT_RESIZABLE};
use alloc::string::String;

pub const WIDTH: u32 = 480;
pub const HEIGHT: u32 = 360;
const EDGE: i32 = 24;

/// The window and the view that every step fills anew.
pub fn open(title: &str) -> (Window, View) {
    let win = Window::new_with_flags(title, -1, -1, WIDTH, HEIGHT, WIN_FLAG_NOT_RESIZABLE);
    let v = View::new();
    v.set_dock(DOCK_FILL);
    v.set_color(theme::colors().window_bg);
    win.add(&v);
    (win, v)
}

/// Escape closes the window like its red button.
pub fn close_with_escape(win: &Window) {
    win.on_key_down(|key| {
        if key.keycode == crate::KEY_ESCAPE {
            crate::quit();
        }
    });
}

/// Starts a step: picture, title and one line of explanation.
pub fn page(v: &View, picture: Option<Icon>, title: &str, detail: &str) {
    let c = theme::colors();
    v.clear();
    if let Some(icon) = picture {
        let view = ImageView::new(64, 64);
        view.set_position(EDGE, 24);
        view.set_scale_mode(SCALE_FIT);
        view.set_pixels(&icon.pixels, icon.width, icon.height);
        v.add(&view);
    }
    // Without an explanation the title stands beside the middle of the picture.
    let y = if detail.is_empty() { 41 } else { 28 };
    label(v, title, 108, y, WIDTH - 132, 20, c.text).set_font(1);
    label(v, detail, 108, 60, WIDTH - 132, 13, c.text_secondary);
}

/// A symbol as picture of a step, drawn for the scale of the display.
pub fn symbol(name: &str, color: u32) -> Option<Icon> {
    let size = crate::dpi::scale_size(64, theme::get_scale_factor());
    Icon::system(name, IconType::Outline, color, size)
}

pub fn label(v: &View, text: &str, x: i32, y: i32, w: u32, size: u32, color: u32) -> Label {
    let l = Label::new(text);
    l.set_position(x, y);
    l.set_size(w, size + 10);
    l.set_color(0);
    l.set_font_size(size);
    l.set_text_color(color);
    v.add(&l);
    l
}

/// A name and its value on one line.
pub fn row(v: &View, name: &str, value: &str, y: i32) {
    let c = theme::colors();
    label(v, name, EDGE, y, 100, 13, c.text_secondary);
    label(v, value, 130, y, WIDTH - 154, 13, c.text);
}

/// Text broken at spaces. Returns the position below it.
pub fn paragraph(v: &View, text: &str, mut y: i32, color: u32) -> i32 {
    let mut line = String::new();
    for word in text.split(' ').chain([""]) {
        if word.is_empty() || line.chars().count() + word.chars().count() > 60 {
            label(v, &line, EDGE, y, WIDTH - 48, 13, color);
            y += 22;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    y
}

/// Places count from the right edge. The main button is number 0.
pub fn button(v: &View, text: &str, place: i32, primary: bool, click: impl FnMut(&ClickEvent) + 'static) {
    add_button(v, text, place, primary, click);
}

/// The main button of a page. The Enter key presses it, too.
pub fn main_button(v: &View, text: &str, click: impl FnMut(&ClickEvent) + 'static) {
    add_button(v, text, 0, true, click).focus();
}

fn add_button(v: &View, text: &str, place: i32, primary: bool, click: impl FnMut(&ClickEvent) + 'static) -> Button {
    let b = Button::new(text);
    b.set_size(116, 34);
    b.set_position(WIDTH as i32 - EDGE - 116 - place * 126, HEIGHT as i32 - 54);
    if primary {
        b.set_color(theme::colors().accent);
    }
    b.on_click(click);
    v.add(&b);
    b
}
