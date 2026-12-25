//! The small card with the parameters of a function above the caret.
use crate::logic::lsp::Signature;
use alloc::format;
use alloc::string::String;
use libanyui_client as ui;
use ui::Widget;

const FONT: u16 = 4;
const SIZE: u16 = 12;
const PAD: i32 = 10;
const ROW: u32 = 18;
const LINE: i32 = 24;

pub struct ParameterHint {
    card: ui::Card,
    count: ui::Label,
    /// In front of the parameter, the parameter, behind it.
    parts: [ui::Label; 3],
    about: ui::Label,
}

fn width(text: &str) -> u32 {
    if text.is_empty() { 0 } else { ui::measure_text(text, FONT, SIZE).0 }
}

/// The end of a text that fits.
fn tail(text: &str, most: u32) -> String {
    if width(text) <= most {
        return String::from(text);
    }
    let starts = text.char_indices().map(|c| c.0);
    let fits = starts.map(|at| format!("…{}", &text[at..])).find(|t| width(t) <= most);
    fits.unwrap_or_default()
}

fn head(text: &str, most: u32) -> String {
    if width(text) <= most {
        return String::from(text);
    }
    let ends = text.char_indices().map(|c| c.0).rev();
    let fits = ends.map(|at| format!("{}…", &text[..at])).find(|t| width(t) <= most);
    fits.unwrap_or_default()
}

impl ParameterHint {
    pub fn new(panel: &ui::View) -> Self {
        let colors = ui::theme::colors();
        let card = ui::Card::new();
        card.set_color(colors.sidebar_bg);
        card.set_visible(false);
        panel.add(&card);
        let label = |color: u32, font: u16| {
            let label = ui::Label::new("");
            label.set_font(font as u32);
            label.set_font_size(SIZE as u32);
            label.set_text_color(color);
            card.add(&label);
            label
        };
        let count = label(colors.text_secondary, 0);
        count.on_click(|_| crate::logic::parameters::next());
        let parts = [label(colors.text_secondary, FONT), label(colors.accent, FONT), label(colors.text_secondary, FONT)];
        let about = label(colors.text_secondary, 0);
        Self { card, count, parts, about }
    }

    pub fn hide(&self) {
        self.card.set_visible(false);
    }

    /// `at` is the number of this function and how many there are.
    pub fn show(&self, editor: &ui::TextEditor, panel: &ui::View, signature: &Signature, at: (usize, usize)) {
        let (panel_width, _) = panel.get_size();
        let most = panel_width.saturating_sub(2 * PAD as u32 + 16).min(720);
        let count = if at.1 > 1 { format!("{}/{}", at.0, at.1) } else { String::new() };
        let count_width = if count.is_empty() { 0 } else { ui::measure_text(&count, 0, SIZE).0 + 10 };
        let room = most.saturating_sub(count_width);

        let label = signature.label.as_str();
        let (from, to) = signature.active.unwrap_or((label.len(), label.len()));
        let active = head(&label[from..to], room);
        let rest = room.saturating_sub(width(&active));
        // The parameter stays visible. The name of the function comes next.
        let before = if from == label.len() { head(label, rest) } else { tail(&label[..from], rest) };
        let after = head(&label[to..], rest.saturating_sub(width(&before)));

        self.count.set_text(&count);
        self.count.set_visible(!count.is_empty());
        self.count.set_position(PAD, 7);
        self.count.set_size(count_width, ROW);
        let mut x = PAD + count_width as i32;
        for (label, text) in self.parts.iter().zip([&before, &active, &after]) {
            let w = width(text);
            label.set_text(text);
            label.set_visible(w > 0);
            label.set_position(x, 7);
            label.set_size(w + 2, ROW);
            x += w as i32;
        }
        let mut inner = (x - PAD) as u32;
        let about = super::notice::fitted(&signature.about, most, SIZE);
        if !about.is_empty() {
            inner = inner.max(ui::measure_text(&about, 0, SIZE).0 + 2);
        }
        self.about.set_visible(!about.is_empty());
        self.about.set_text(&about);
        self.about.set_position(PAD, 7 + ROW as i32 + 2);
        self.about.set_size(inner, ROW);

        let height = if about.is_empty() { ROW + 12 } else { 2 * ROW + 16 };
        let (ex, ey) = editor.get_position();
        let (cx, cy) = editor.caret_position();
        let left = (ex + cx).min(panel_width as i32 - inner as i32 - 2 * PAD - 8).max(0);
        // The list of suggestions opens below the caret.
        let above = ey + cy - LINE - height as i32 - 2;
        self.card.set_position(left, if above >= ey { above } else { ey + cy + 4 });
        self.card.set_size(inner + 2 * PAD as u32, height);
        self.card.set_visible(true);
        self.card.bring_to_front();
    }
}
