//! The card with a definition below the caret.
use crate::logic::config::Config;
use crate::logic::lsp::Position;
use crate::util::path;
use alloc::format;
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

const HEAD: u32 = 34;
const ROWS: u32 = 13;
const GAP: i32 = 12;

pub struct DefinitionCard {
    card: ui::Card,
    title: ui::Label,
    text: ui::TextEditor,
}

impl DefinitionCard {
    pub fn new(panel: &ui::View) -> Self {
        let colors = ui::theme::colors();
        let card = ui::Card::new();
        card.set_color(colors.sidebar_bg);
        card.set_visible(false);
        panel.add(&card);

        let head = ui::View::new();
        head.set_dock(ui::DOCK_TOP);
        head.set_size(400, HEAD);
        head.set_color(colors.sidebar_bg);
        head.set_margin(1, 1, 1, 0);
        card.add(&head);
        let button = |icon: &str, tip: &str, act: fn()| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(30, 28);
            button.set_margin(0, 3, 4, 3);
            button.set_system_icon(icon, ui::IconType::Outline, colors.text, 18);
            button.set_tooltip(tip);
            button.on_click(move |_| act());
            head.add(&button);
        };
        button("x", t("Close"), crate::logic::peek::hide);
        button("external-link", t("Open File"), crate::logic::peek::open);
        let title = ui::Label::new("");
        title.set_dock(ui::DOCK_FILL);
        title.set_font_size(13);
        title.set_margin(12, 8, 8, 6);
        title.set_text_color(colors.text_secondary);
        head.add(&title);

        let text = ui::TextEditor::new(400, 200);
        text.set_dock(ui::DOCK_FILL);
        text.set_margin(1, 0, 1, 6);
        text.set_show_line_numbers(true);
        card.add(&text);
        Self { card, title, text }
    }

    pub fn show(&self, editor: &ui::TextEditor, panel: &ui::View, config: &Config, file: &str, text: &str, at: Position) {
        self.title.set_text(&format!("{}  {}", path::basename(file), at.line + 1));
        let row = config.line_height;
        let (width, height) = panel.get_size();
        let (ex, ey) = editor.get_position();
        let (_, cy) = editor.caret_position();
        let (_, eh) = editor.get_size();
        let tall = (HEAD + ROWS * row + 8).min(eh.saturating_sub(row + 8)).max(HEAD + 3 * row);
        // Below the line. Where that is too low, above it.
        let below = ey + cy + 2;
        let above = ey + cy - row as i32 - 2 - tall as i32;
        let y = if below + tall as i32 <= height as i32 { below } else { above.max(ey) };
        self.card.set_position(ex + GAP, y);
        let wide = width.saturating_sub(ex as u32 + 2 * GAP as u32);
        self.card.set_size(wide, tall);
        // The layout comes later, but the text has to know now what fits.
        self.text.set_size(wide.saturating_sub(2), tall.saturating_sub(HEAD + 7));
        self.text.set_wraps(config.word_wrap);
        self.text.set_read_only(false);
        self.text.set_editor_font(4, config.font_size);
        self.text.set_line_height(config.line_height);
        self.text.set_tab_width(config.tab_width);
        super::editor_view::color(&self.text, file, &config.syntax_dir);
        self.text.set_text(text);
        self.text.set_read_only(true);
        self.card.set_visible(true);
        self.card.bring_to_front();
        // This centers the line, and what follows a definition matters more.
        self.text.set_cursor(0, 0);
        self.text.ensure_line_visible((at.line + ROWS / 2 - 1).min(self.text.line_count().saturating_sub(1)));
        self.text.set_cursor(at.line, 0);
        self.text.focus();
    }

    pub fn hide(&self) {
        self.card.set_visible(false);
    }
}
