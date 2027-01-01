//! A question with a longer text and up to three answers.
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::Cell;

use crate::{
    dpi, theme, Button, Icon, Label, Widget, Window, KEY_ENTER, KEY_ESCAPE, WIN_FLAG_NOT_RESIZABLE,
    WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE,
};

const WIDTH: u32 = 480;
const TEXT: u32 = WIDTH - 86;

pub struct QuestionBox;

impl QuestionBox {
    /// Shows the question in front of `owner` and returns at once.
    ///
    /// The first answer is the suggested one, stands on the right and is also
    /// given by Return. The last one changes nothing and is also given by
    /// Escape and by closing the window. `on_answer` runs exactly once.
    pub fn show(owner: &Window, title: &str, question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
        let tc = theme::colors();
        let question = lines(question, 14);
        let detail = lines(detail, 12);
        let middle = 22 + question.len() as u32 * 20 + 6;
        let height = middle + detail.len() as u32 * 18 + 72;
        let flags = WIN_FLAG_NOT_RESIZABLE | WIN_FLAG_NO_MINIMIZE | WIN_FLAG_NO_MAXIMIZE;
        let win = Window::new_with_flags(title, -1, -1, WIDTH, height, flags);
        win.set_color(tc.window_bg);
        win.set_modal(owner);

        let size = dpi::scale_size(32, theme::get_scale_factor());
        if let Some(icon) = Icon::load_scaled(anyos_std::icons::WARNING_ICON, size) {
            let icon = icon.into_image_view(32, 32);
            icon.set_position(20, 22);
            win.add(&icon);
        }
        let write = |rows: &[String], y: u32, step: u32, color: u32, size: u32| {
            for (n, row) in rows.iter().enumerate() {
                let label = Label::new(row);
                label.set_position(66, (y + n as u32 * step) as i32);
                label.set_size(TEXT, step);
                label.set_font_size(size);
                label.set_text_color(color);
                win.add(&label);
            }
        };
        write(&question, 20, 20, tc.text, 14);
        write(&detail, middle, 18, tc.text_secondary, 12);

        let last = answers.len().saturating_sub(1);
        // Closing the window reports a second time.
        let waiting = Rc::new(Cell::new(Some(on_answer)));
        let answer = move |n: usize| {
            if let Some(run) = waiting.take() {
                win.destroy();
                run(n);
            }
        };
        let mut right = WIDTH as i32 - 20;
        for (n, text) in answers.iter().enumerate() {
            let button = Button::new(text);
            let width = (crate::measure_text(text, 0, 13).0 + 32).max(90);
            right -= width as i32;
            button.set_size(width, 30);
            button.set_position(right, height as i32 - 50);
            right -= 10;
            if n == 0 {
                button.set_color(tc.accent);
            }
            let reply = answer.clone();
            button.on_click(move |_| reply(n));
            win.add(&button);
            if n == 0 {
                button.focus();
            }
        }
        let reply = answer.clone();
        win.on_close(move |_| reply(last));
        win.on_key_down(move |key| match key.keycode {
            KEY_ESCAPE => answer(last),
            KEY_ENTER => answer(0),
            _ => {}
        });
    }
}

/// The text in rows that are narrow enough.
fn lines(text: &str, size: u16) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.lines() {
        let mut row = String::new();
        for word in part.split(' ') {
            let longer = if row.is_empty() { String::from(word) } else { alloc::format!("{row} {word}") };
            if !row.is_empty() && crate::measure_text(&longer, 0, size).0 > TEXT {
                out.push(core::mem::replace(&mut row, String::from(word)));
            } else {
                row = longer;
            }
        }
        out.push(row);
    }
    out
}
