use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::{Cell, RefCell};

use crate::{
    dpi, lib, theme, Button, Icon, Label, Widget, Window, KEY_ESCAPE, WIN_FLAG_ALWAYS_ON_TOP,
    WIN_FLAG_NOT_RESIZABLE, WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE,
};

/// Message box type — determines the icon and accent color.
#[derive(Clone, Copy)]
pub enum MessageBoxType {
    /// Red exclamation mark — for errors and critical alerts.
    Alert = 0,
    /// Blue "i" icon — for informational messages.
    Info = 1,
    /// Yellow exclamation mark — for warnings.
    Warning = 2,
}

/// A modal message dialog that blocks until the user clicks the button.
pub struct MessageBox;

impl MessageBox {
    /// Show a modal message box and block until dismissed.
    ///
    /// # Arguments
    /// * `msg_type` — `Alert`, `Info`, or `Warning` (controls icon/color).
    /// * `text` — The message to display.
    /// * `button_text` — Label for the dismiss button. Defaults to `"OK"` if `None`.
    pub fn show(msg_type: MessageBoxType, text: &str, button_text: Option<&str>) {
        let btn = button_text.unwrap_or("OK");
        (lib().message_box)(
            msg_type as u32,
            text.as_ptr(),
            text.len() as u32,
            btn.as_ptr(),
            btn.len() as u32,
        );
    }

    /// Ask before something is deleted. Returns at once; `on_accept` runs only
    /// if the user clicks `action`. Cancel, Escape and closing the window
    /// leave everything as it is.
    ///
    /// * `question` - one line, for example `Move "a.txt" to Trash?`
    /// * `detail` - more in a quieter color, may be empty. Long texts take several lines
    /// * `action` - names what happens, for example `Move to Trash`
    pub fn confirm(question: &str, detail: &str, action: &str, on_accept: impl FnOnce() + 'static) {
        Self::accept(question, detail, action, theme::colors().destructive, on_accept);
    }

    /// Like [`Self::confirm`], for a step that deletes nothing.
    pub fn offer(question: &str, detail: &str, action: &str, on_accept: impl FnOnce() + 'static) {
        Self::accept(question, detail, action, theme::colors().accent, on_accept);
    }

    fn accept(question: &str, detail: &str, action: &str, color: u32, on_accept: impl FnOnce() + 'static) {
        let mut on_accept = Some(on_accept);
        Self::choice(action, question, detail, action, color, anyos_std::i18n::t("Cancel"), move |yes| {
            if let Some(run) = on_accept.take().filter(|_| yes) {
                run();
            }
        });
    }

    /// Ask the user for permission. Returns at once. `on_answer` runs exactly
    /// once: with true for `action`, with false for `refuse`, Escape and
    /// closing the window.
    pub fn ask(question: &str, detail: &str, action: &str, refuse: &str, on_answer: impl FnMut(bool) + 'static) {
        Self::choice(anyos_std::i18n::t("Permission"), question, detail, action, theme::colors().accent, refuse, on_answer);
    }

    /// Like [`MessageBox::ask`], with a title of its own. `owner` takes no
    /// input until there is an answer. `lost` says that something goes away.
    pub fn question(owner: &Window, title: &str, question: &str, detail: &str, action: &str, lost: bool, on_answer: impl FnMut(bool) + 'static) {
        let tc = theme::colors();
        let color = if lost { tc.destructive } else { tc.accent };
        Self::choice(title, question, detail, action, color, anyos_std::i18n::t("Cancel"), on_answer).set_modal(owner);
    }

    fn choice(
        title: &str,
        question: &str,
        detail: &str,
        action: &str,
        color: u32,
        refuse: &str,
        on_answer: impl FnMut(bool) + 'static,
    ) -> Window {
        const W: u32 = 420;
        const LINE_H: u32 = 18;
        let details = wrapped(detail, W - 86);
        let more = details.len().saturating_sub(1) as u32 * LINE_H;
        let height = 144 + more;
        let tc = theme::colors();
        let win = Window::new_with_flags(
            title,
            -1,
            -1,
            W,
            height,
            WIN_FLAG_NOT_RESIZABLE | WIN_FLAG_NO_MINIMIZE | WIN_FLAG_NO_MAXIMIZE | WIN_FLAG_ALWAYS_ON_TOP,
        );
        win.set_color(tc.window_bg);

        let size = dpi::scale_size(32, theme::get_scale_factor());
        if let Some(icon) = Icon::load_scaled(anyos_std::icons::WARNING_ICON, size) {
            let icon = icon.into_image_view(32, 32);
            icon.set_position(20, 22);
            win.add(&icon);
        }
        let line = |text: &str, y: i32, color: u32, font_size: u32| {
            let label = Label::new(text);
            label.set_position(66, y);
            label.set_size(W - 86, 20);
            label.set_font_size(font_size);
            label.set_text_color(color);
            win.add(&label);
        };
        line(question, if detail.is_empty() { 28 } else { 20 }, tc.text, 14);
        for (i, text) in details.iter().enumerate() {
            line(text, 44 + (i as u32 * LINE_H) as i32, tc.text_secondary, 12);
        }

        let accept = Button::new(action);
        let width = (crate::measure_text(action, 0, 13).0 + 32).max(100);
        accept.set_size(width, 30);
        accept.set_position((W - 20 - width) as i32, height as i32 - 50);
        accept.set_color(color);
        // Closing the window reports a second time.
        let answered = Cell::new(false);
        let on_answer = RefCell::new(on_answer);
        let answer = Rc::new(move |yes: bool| {
            if !answered.replace(true) {
                win.destroy();
                (on_answer.borrow_mut())(yes);
            }
        });
        let reply = answer.clone();
        accept.on_click(move |_| reply(true));

        let cancel = Button::new(refuse);
        let narrow = (crate::measure_text(refuse, 0, 13).0 + 32).max(100);
        cancel.set_size(narrow, 30);
        cancel.set_position((W - 30 - width - narrow) as i32, height as i32 - 50);
        let reply = answer.clone();
        cancel.on_click(move |_| reply(false));
        let reply = answer.clone();
        win.on_close(move |_| reply(false));
        win.add(&cancel);
        win.add(&accept);
        // Return does nothing that cannot be undone.
        cancel.focus();

        win.on_key_down(move |key| {
            if key.keycode == KEY_ESCAPE {
                answer(false);
            }
        });
        win
    }
}

/// The text in lines that fit into this width.
fn wrapped(text: &str, width: u32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let longer = alloc::format!("{line} {word}");
            if crate::measure_text(&longer, 0, 12).0 <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word.into());
    }
    lines
}
