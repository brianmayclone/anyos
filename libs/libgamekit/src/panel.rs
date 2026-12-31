//! A small card over the middle of the board: a heading, some lines and the
//! one thing to do next. For a won game or a pause.

use anyos_std::{format, String, Vec};
use libanyui_client::{self as ui, theme, Widget};

const WIDTH: u32 = 320;
const LINE: u32 = 20;
/// What stays free beside the card in a narrow window, both sides together
const FREE: u32 = 56;

pub struct Panel {
    card: ui::GroupBox,
    title: ui::Label,
    text: ui::Label,
    button: ui::Button,
    /// The lines as given, before they are broken
    words: core::cell::RefCell<String>,
    /// Of the button
    width: core::cell::Cell<u32>,
}

impl Panel {
    /// Add it after the board, so that it lies above.
    pub fn new(parent: &ui::Container, run: impl FnMut() + 'static) -> Self {
        let card = ui::GroupBox::new("");
        let title = ui::Label::new("");
        title.set_font(1);
        title.set_font_size(20);
        title.set_text_align(ui::TEXT_ALIGN_CENTER);
        let text = ui::Label::new("");
        text.set_font_size(13);
        text.set_text_align(ui::TEXT_ALIGN_CENTER);
        let button = ui::Button::new("");
        card.add(&title);
        card.add(&text);
        card.add(&button);
        card.set_visible(false);
        parent.add(&card);
        let mut run = run;
        button.on_click(move |_| run());
        let panel = Self { card, title, text, button, words: Default::default(), width: Default::default() };
        panel.recolor();
        panel
    }

    pub fn recolor(&self) {
        let colors = theme::colors();
        // The board has the colour of a card too, so this one stands out from it.
        let share = if theme::is_light() { 0 } else { 24 };
        self.card.set_color(crate::board::mix(colors.card_bg, colors.text, share));
        self.title.set_text_color(colors.text);
        self.text.set_text_color(colors.text_secondary);
        ui::form::primary(&self.button);
    }

    /// `text` may have several lines.
    pub fn show(&self, board: &crate::board::Board, title: &str, text: &str, action: &str) {
        self.title.set_text(title);
        *self.words.borrow_mut() = String::from(text);
        self.button.set_text(action);
        self.width.set((ui::measure_text(action, 0, 14).0 + 48).max(140));
        self.card.set_visible(true);
        self.fit(board);
        self.button.focus();
    }

    pub fn hide(&self) {
        self.card.set_visible(false);
    }

    /// Back to the middle after the window has a new size. Narrower than usual
    /// if the board is.
    pub fn fit(&self, board: &crate::board::Board) {
        let ((x, y), (w, h)) = (board.canvas.get_position(), board.canvas.get_size());
        let width = WIDTH.min(w.saturating_sub(FREE)).max(self.width.get() + 16);
        let text: Vec<String> = self.words.borrow().lines().map(|line| wrapped(line, width - 16)).collect();
        let text = text.join("\n");
        let lines = text.lines().count() as u32 * LINE;
        let height = 58 + lines + 16 + 32 + 22;
        self.text.set_text(&text);
        self.card.set_size(width, height);
        self.card.set_position(x + (w as i32 - width as i32) / 2, y + (h as i32 - height as i32) / 2);
        self.title.set_position(8, 22);
        self.title.set_size(width - 16, 28);
        self.text.set_position(8, 58);
        self.text.set_size(width - 16, lines);
        let button = self.width.get();
        self.button.set_size(button, 32);
        self.button.set_position((width as i32 - button as i32) / 2, height as i32 - 22 - 32);
    }
}

/// Breaks a line of small text between words.
pub fn wrapped(text: &str, width: u32) -> String {
    let (mut all, mut line) = (String::new(), String::new());
    for word in text.split(' ') {
        let longer = if line.is_empty() { String::from(word) } else { format!("{line} {word}") };
        if !line.is_empty() && ui::measure_text(&longer, 0, 13).0 > width {
            all.push_str(&line);
            all.push('\n');
            line = String::from(word);
        } else {
            line = longer;
        }
    }
    all + &line
}
