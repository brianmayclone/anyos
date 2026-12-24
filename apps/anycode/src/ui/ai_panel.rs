use alloc::format;
use alloc::string::String;
use anyos_std::i18n::t;
use core::cell::Cell;
use libanyui_client as ui;
use ui::IconType;

use crate::logic::ai::AiProvider;

/// A conversation with the assistant, its usual tasks above.
pub struct AiPanel {
    pub panel: ui::View,
    /// Stands here until an assistant is set up.
    setup: ui::View,
    talk: ui::View,
    chat_area: ui::TextArea,
    pub input_field: ui::TextField,
    pub btn_send: ui::PlainButton,
    pub btn_explain: ui::PlainButton,
    pub btn_refactor: ui::PlainButton,
    pub btn_fix: ui::PlainButton,
    pub btn_generate: ui::PlainButton,
    pub btn_test: ui::PlainButton,
    pub btn_review: ui::PlainButton,
    pub btn_settings: ui::PlainButton,
    pub btn_clear: ui::PlainButton,
    pub btn_setup: ui::Button,
    /// What it does right now, otherwise who answers.
    status: ui::Label,
    provider: Cell<&'static str>,
}

fn area(dock: u32, height: u32) -> ui::View {
    let view = ui::View::new();
    view.set_dock(dock);
    view.set_size(200, height);
    view.set_color(ui::theme::colors().sidebar_bg);
    view
}

impl AiPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = area(ui::DOCK_FILL, 400);

        let header = area(ui::DOCK_TOP, 40);
        panel.add(&header);
        let tool = |icon: &str, tip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 6, 4, 6);
            button.set_system_icon(icon, IconType::Outline, tc.text, 17);
            button.set_tooltip(tip);
            header.add(&button);
            button
        };
        // The first one added is the rightmost.
        let btn_settings = tool("settings", t("AI Settings"));
        let btn_clear = tool("trash", t("Clear Conversation"));
        let title = super::title(t("AI Assistant"));
        title.set_dock(ui::DOCK_FILL);
        header.add(&title);

        // ── Without an assistant ──
        let setup = area(ui::DOCK_FILL, 300);
        panel.add(&setup);
        let symbol = ui::ImageView::new(40, 40);
        symbol.set_dock(ui::DOCK_TOP);
        symbol.set_margin(0, 30, 0, 12);
        symbol.set_scale_mode(ui::SCALE_FIT);
        if let Some(icon) = ui::Icon::system("sparkles", IconType::Outline, tc.accent, 40) {
            symbol.set_pixels(&icon.pixels, icon.width, icon.height);
        }
        setup.add(&symbol);
        let words = |text: &str, height, size, color| {
            let label = ui::Label::new(text);
            label.set_dock(ui::DOCK_TOP);
            label.set_size(200, height);
            label.set_margin(14, 0, 14, 4);
            label.set_font_size(size);
            label.set_text_color(color);
            label.set_text_align(ui::TEXT_ALIGN_CENTER);
            setup.add(&label);
        };
        words(t("Ask about your code"), 22, 15, tc.text);
        words(t("Choose who answers and"), 17, 12, tc.text_secondary);
        words(t("enter your own API key."), 17, 12, tc.text_secondary);
        let place = area(ui::DOCK_TOP, 50);
        setup.add(&place);
        let btn_setup = ui::Button::new(t("Set Up..."));
        btn_setup.set_dock(ui::DOCK_FILL);
        btn_setup.set_margin(50, 10, 50, 8);
        btn_setup.set_color(tc.accent);
        place.add(&btn_setup);

        // ── Conversation ──
        let talk = area(ui::DOCK_FILL, 300);
        talk.set_visible(false);
        panel.add(&talk);
        let actions = ui::FlowPanel::new();
        actions.set_dock(ui::DOCK_TOP);
        actions.set_size(200, 92);
        actions.set_color(tc.sidebar_bg);
        actions.set_padding(8, 0, 4, 0);
        talk.add(&actions);
        let action = |icon: &str, text: &str, tip: &str| {
            let button = ui::PlainButton::new(text);
            button.set_size(112, 28);
            button.set_left_aligned(true);
            button.set_system_icon(icon, IconType::Outline, tc.text, 17);
            button.set_text_color(tc.text);
            button.set_font_size(12);
            button.set_tooltip(tip);
            actions.add(&button);
            button
        };
        let btn_explain = action("help-circle", t("Explain"), t("Explain this file"));
        let btn_review = action("eye-check", t("Review"), t("Look for weak places in this file"));
        let btn_fix = action("bug", t("Fix"), t("Find and correct errors in this file"));
        let btn_refactor = action("arrows-shuffle", t("Refactor"), t("Improve the structure of this file"));
        let btn_test = action("flask", t("Tests"), t("Write tests for this file"));
        let btn_generate = action("wand", t("Generate"), t("Continue this file"));

        let status = ui::Label::new("");
        status.set_dock(ui::DOCK_BOTTOM);
        status.set_size(200, 18);
        status.set_margin(14, 0, 8, 6);
        status.set_font_size(12);
        status.set_text_color(tc.text_secondary);
        talk.add(&status);

        let entry = area(ui::DOCK_BOTTOM, 42);
        talk.add(&entry);
        let btn_send = ui::PlainButton::new("");
        btn_send.set_dock(ui::DOCK_RIGHT);
        btn_send.set_size(30, 30);
        btn_send.set_margin(0, 6, 6, 6);
        btn_send.set_system_icon("send", IconType::Outline, tc.accent, 19);
        btn_send.set_tooltip(t("Send"));
        entry.add(&btn_send);
        let input_field = ui::TextField::new();
        input_field.set_dock(ui::DOCK_FILL);
        input_field.set_size(160, 30);
        input_field.set_margin(10, 6, 4, 6);
        input_field.set_font_size(13);
        input_field.set_placeholder(t("Ask a question"));
        entry.add(&input_field);

        let chat_area = ui::TextArea::new();
        chat_area.set_dock(ui::DOCK_FILL);
        chat_area.set_margin(6, 4, 4, 0);
        chat_area.set_font_size(13);
        chat_area.set_read_only(true);
        // Lines end at the edge.
        chat_area.set_state(3);
        chat_area.set_color(super::NO_FIELD);
        chat_area.set_text_color(tc.text);
        talk.add(&chat_area);

        Self {
            panel,
            setup,
            talk,
            chat_area,
            input_field,
            btn_send,
            btn_explain,
            btn_refactor,
            btn_fix,
            btn_generate,
            btn_test,
            btn_review,
            btn_settings,
            btn_clear,
            btn_setup,
            status,
            provider: Cell::new(""),
        }
    }

    /// Get the user's input text.
    pub fn get_input(&self) -> String {
        let mut buf = [0u8; 4096];
        let len = self.input_field.get_text(&mut buf);
        if len == 0 {
            return String::new();
        }
        match core::str::from_utf8(&buf[..len as usize]) {
            Ok(s) => String::from(s),
            Err(_) => String::new(),
        }
    }

    /// Clear the input field.
    pub fn clear_input(&self) {
        self.input_field.set_text("");
    }

    /// Append a user message to the chat.
    pub fn append_user_message(&self, msg: &str) {
        self.append_to_chat(&format!("{}\n{}\n\n", t("You"), msg));
    }

    /// Append an AI response to the chat.
    pub fn append_ai_response(&self, msg: &str) {
        self.append_to_chat(&format!("{}\n{}\n\n", self.provider.get(), msg));
    }

    pub fn append_error(&self, msg: &str) {
        self.append_to_chat(&format!("{}\n\n", msg));
    }

    /// Empty: at rest.
    pub fn set_status(&self, msg: &str) {
        self.status.set_text(if msg.is_empty() { self.provider.get() } else { msg });
    }

    pub fn clear_chat(&self) {
        self.chat_area.set_text("");
        self.set_status("");
    }

    /// Who answers, and whether anybody can.
    pub fn set_provider(&self, provider: AiProvider, ready: bool) {
        self.provider.set(provider.display_name());
        self.set_status("");
        self.setup.set_visible(!ready);
        self.talk.set_visible(ready);
        self.btn_clear.set_visible(ready);
    }

    fn append_to_chat(&self, text: &str) {
        let mut buf = [0u8; 32768];
        let existing = self.chat_area.get_text(&mut buf) as usize;
        let add = text.len().min(buf.len() - existing);
        buf[existing..existing + add].copy_from_slice(&text.as_bytes()[..add]);
        let total = existing + add;
        if let Ok(full) = core::str::from_utf8(&buf[..total]) {
            self.chat_area.set_text(full);
        }
    }
}
