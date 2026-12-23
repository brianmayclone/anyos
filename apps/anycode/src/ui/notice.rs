//! Small messages in the lower right corner of the window. They do not keep
//! the user from working. The next one is shown when the first is gone.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;

const WIDTH: u32 = 380;
const MARGIN: i32 = 16;
const LINES: usize = 5;
const MOST: usize = 20;
/// Milliseconds until a message without a question goes away.
const SHOWN: u32 = 9000;

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

struct Notice {
    /// Names a message that may be taken back. Empty for all others.
    name: String,
    level: Level,
    title: String,
    text: String,
    choices: Vec<String>,
    done: Box<dyn FnMut(Option<usize>)>,
}

struct State {
    waiting: Vec<Notice>,
    card: Option<(ui::Card, u32)>,
    timer: u32,
}

static mut STATE: State = State { waiting: Vec::new(), card: None, timer: 0 };

fn state() -> &'static mut State {
    unsafe { &mut *core::ptr::addr_of_mut!(STATE) }
}

/// `done` gets the chosen button, None when the message was closed.
pub fn show(
    name: &str,
    level: Level,
    title: &str,
    text: &str,
    choices: &[&str],
    done: impl FnMut(Option<usize>) + 'static,
) {
    let s = state();
    let known = s.waiting.iter().any(|n| {
        !name.is_empty() && n.name == name || choices.is_empty() && n.title == title && n.text == text
    });
    let mut done = Box::new(done);
    if known || s.waiting.len() >= MOST {
        done(None);
        return;
    }
    s.waiting.push(Notice {
        name: String::from(name),
        level,
        title: String::from(title),
        text: String::from(text),
        choices: choices.iter().take(3).map(|c| String::from(*c)).collect(),
        done,
    });
    if s.waiting.len() == 1 {
        present();
    }
}

/// Takes a message back without an answer.
pub fn remove(name: &str) {
    let s = state();
    let Some(i) = s.waiting.iter().position(|n| n.name == name) else {
        return;
    };
    s.waiting.remove(i);
    if i == 0 {
        present();
    }
}

fn close(choice: Option<usize>) {
    let s = state();
    if s.waiting.is_empty() {
        return;
    }
    let mut notice = s.waiting.remove(0);
    present();
    (notice.done)(choice);
}

/// Keeps the message in the corner when the window changes its size.
pub fn fit() {
    if let Some((card, height)) = &state().card {
        let (w, h) = ui::Control::from_id(crate::app().window).get_size();
        // Above the status bar.
        card.set_position(
            w as i32 - WIDTH as i32 - MARGIN,
            (h as i32 - *height as i32 - 28 - MARGIN).max(0),
        );
    }
}

fn present() {
    let s = state();
    if s.timer != 0 {
        ui::kill_timer(s.timer);
        s.timer = 0;
    }
    if let Some((card, _)) = s.card.take() {
        card.remove();
    }
    let Some(notice) = s.waiting.first() else {
        return;
    };
    let tc = ui::theme::colors();
    let lines = wrap(&notice.text, WIDTH - 68, 12, LINES);
    let text_height = lines.len() as u32 * 18;
    let buttons = !notice.choices.is_empty();
    let height = 46 + text_height + if buttons { 44 } else { 10 };
    let card = ui::Card::new();
    card.set_size(WIDTH, height);

    let (icon, tint) = match notice.level {
        Level::Info => ("info-circle", tc.accent),
        Level::Warning => ("alert-triangle", tc.warning),
        Level::Error => ("alert-circle", tc.destructive),
    };
    if let Some(icon) = ui::Icon::system(icon, ui::IconType::Outline, tint, 20) {
        let image = icon.into_image_view(20, 20);
        image.set_position(16, 14);
        card.add(&image);
    }
    let title = ui::Label::new(&fitted(&notice.title, WIDTH - 100, 14));
    title.set_position(48, 14);
    title.set_size(WIDTH - 96, 20);
    title.set_font_size(14);
    title.set_text_color(tc.text);
    card.add(&title);
    for (i, line) in lines.iter().enumerate() {
        let label = ui::Label::new(line);
        label.set_position(48, 38 + i as i32 * 18);
        label.set_size(WIDTH - 64, 18);
        label.set_font_size(12);
        label.set_text_color(tc.text_secondary);
        card.add(&label);
    }
    let close_button = ui::PlainButton::new("");
    close_button.set_position(WIDTH as i32 - 36, 10);
    close_button.set_size(26, 26);
    close_button.set_system_icon("x", ui::IconType::Outline, tc.text_secondary, 16);
    close_button.set_tooltip(t("Close"));
    close_button.on_click(|_| close(None));
    card.add(&close_button);

    // The first choice is the usual one and stands on the right.
    let mut right = WIDTH as i32 - 16;
    for (i, choice) in notice.choices.iter().enumerate() {
        let room = (right - 16).max(0) as u32;
        if room < 60 {
            break;
        }
        let label = fitted(choice, room.min(180) - 28, 12);
        let width = (ui::measure_text(&label, 0, 12).0 + 28).max(76);
        let button = ui::Button::new(&label);
        button.set_font_size(12);
        button.set_size(width, 28);
        button.set_position(right - width as i32, height as i32 - 40);
        button.set_color(if i == 0 { tc.accent } else { tc.control_bg });
        button.set_tooltip(choice);
        button.on_click(move |_| close(Some(i)));
        card.add(&button);
        right -= width as i32 + 8;
    }
    crate::app().main_window().add(&card);
    s.card = Some((card, height));
    fit();
    if !buttons {
        s.timer = ui::set_timer(SHOWN, || close(None));
    }
}

/// Shortens a text to a width. Labels do not clip.
pub fn fitted(text: &str, width: u32, size: u16) -> String {
    let text = text.lines().next().unwrap_or("");
    if ui::measure_text(text, 0, size).0 <= width {
        return String::from(text);
    }
    let ends: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let fits = |n: &usize| ui::measure_text(&format!("{}…", text[..*n].trim_end()), 0, size).0 <= width;
    let count = ends.partition_point(fits);
    let end = count.checked_sub(1).map_or(0, |i| ends[i]);
    format!("{}…", text[..end].trim_end())
}

/// Breaks a text at blanks.
pub fn wrap(text: &str, width: u32, size: u16, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let longer = if line.is_empty() { String::from(word) } else { format!("{line} {word}") };
            if line.is_empty() || ui::measure_text(&longer, 0, size).0 <= width {
                line = longer;
            } else {
                lines.push(core::mem::replace(&mut line, String::from(word)));
            }
        }
        lines.push(line);
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            last.push('…');
        }
    }
    lines.iter().map(|l| fitted(l, width, size)).collect()
}
