//! Small windows in front of the program: a question with up to three answers, and one
//! line of text.
use crate::{app, ui};
use alloc::{rc::Rc, string::String, vec::Vec};
use anyos_std::i18n::t;
use core::cell::Cell;

const WIDTH: u32 = 460;
const FLAGS: u32 = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;

pub fn complain(text: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Alert, text, Some(t("OK")));
}

/// The first answer is the suggested one and also given by Return. The last one changes
/// nothing and is also given by Escape. `on_answer` runs once.
pub fn ask(question: &str, detail: &str, answers: &[&str], on_answer: impl FnOnce(usize) + 'static) {
    let tc = ui::theme::colors();
    let (question, detail) = (lines(question, 14), lines(detail, 12));
    let middle = 26 + question.len() as u32 * 20;
    let height = middle + detail.len() as u32 * 18 + 72;
    let win = ui::Window::new_with_flags(crate::NAME, -1, -1, WIDTH, height, FLAGS);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    for (rows, y, step, colour, size) in [(&question, 20, 20, tc.text, 14), (&detail, middle, 18, tc.text_secondary, 12)] {
        for (n, row) in rows.iter().enumerate() {
            let label = ui::Label::new(row);
            label.set_position(20, (y + n as u32 * step) as i32);
            label.set_size(WIDTH - 40, step);
            label.set_font_size(size);
            label.set_text_color(colour);
            win.add(&label);
        }
    }
    let last = answers.len().saturating_sub(1);
    // Closing the window reports a second time.
    let waiting = Rc::new(Cell::new(Some(on_answer)));
    let answer = move |n: usize| {
        if let Some(run) = waiting.take() {
            win.destroy();
            app().board.canvas.focus();
            run(n);
        }
    };
    let mut right = WIDTH as i32 - 20;
    for (n, text) in answers.iter().enumerate() {
        let button = ui::Button::new(text);
        let width = (ui::measure_text(text, 0, 13).0 + 32).max(90);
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
        ui::KEY_ESCAPE => answer(last),
        ui::KEY_ENTER => answer(0),
        _ => {}
    });
}

/// Asks for one line. `on_accept` says whether the text can be used, otherwise the
/// window stays.
pub fn line(title: &str, text: &str, action: &str, on_accept: impl Fn(&str) -> bool + 'static) {
    let tc = ui::theme::colors();
    let win = ui::Window::new_with_flags(title, -1, -1, 340, 116, FLAGS);
    win.set_color(tc.window_bg);
    win.set_modal(&app().win);
    let field = ui::TextField::new();
    field.set_position(20, 18);
    field.set_size(300, 30);
    field.set_text(text);
    win.add(&field);
    let accept = Rc::new(move || {
        if on_accept(read(&field).trim()) {
            win.destroy();
            app().board.canvas.focus();
        }
    });
    let close = move || {
        win.destroy();
        app().board.canvas.focus();
    };
    let mut right = 320;
    for (n, text) in [action, t("Cancel")].into_iter().enumerate() {
        let button = ui::Button::new(text);
        let width = (ui::measure_text(text, 0, 13).0 + 32).max(90);
        right -= width as i32;
        button.set_position(right, 66);
        button.set_size(width, 30);
        right -= 10;
        if n == 0 {
            button.set_color(tc.accent);
        }
        let accept = accept.clone();
        button.on_click(move |_| if n == 0 { accept() } else { close() });
        win.add(&button);
    }
    let submit = accept.clone();
    field.on_submit(move |_| submit());
    win.on_key_down(move |key| {
        if key.keycode == ui::KEY_ESCAPE {
            close();
        }
    });
    field.focus();
    field.select_all();
}

/// The whole text of a field. Formulas can be long.
pub fn read(field: &ui::TextField) -> String {
    let mut buffer = alloc::vec![0u8; 64 << 10];
    let length = (field.get_text(&mut buffer) as usize).min(buffer.len());
    buffer.truncate(length);
    String::from_utf8(buffer).unwrap_or_default()
}

/// The text in rows that are narrow enough.
fn lines(text: &str, size: u16) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.lines() {
        let mut row = String::new();
        for word in part.split(' ') {
            let longer = if row.is_empty() { String::from(word) } else { alloc::format!("{row} {word}") };
            if !row.is_empty() && ui::measure_text(&longer, 0, size).0 > WIDTH - 40 {
                out.push(core::mem::replace(&mut row, String::from(word)));
            } else {
                row = longer;
            }
        }
        out.push(row);
    }
    out
}
