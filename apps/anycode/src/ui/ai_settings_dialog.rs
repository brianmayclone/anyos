use alloc::format;
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use crate::logic::ai::{AiClient, AiConfig, AiProvider};

const DLG_W: u32 = 520;
const DLG_H: u32 = 340;

/// The fields for an assistant, in its own dialog and in the settings.
#[derive(Clone, Copy)]
pub struct AiForm {
    provider: ui::DropDown,
    key: ui::TextField,
    model: ui::DropDown,
    tokens: ui::TextField,
    endpoint: ui::TextField,
}

impl AiForm {
    /// Rows from `y` on, each with its name at `left` and its field at `middle`.
    pub fn new(parent: &ui::View, left: i32, middle: i32, width: u32, y: i32) -> Self {
        let tc = ui::theme::colors();
        let name = |row: i32, text: &str| {
            let label = ui::Label::new(text);
            label.set_position(left, y + row + 5);
            label.set_font_size(13);
            label.set_text_color(tc.text);
            parent.add(&label);
        };
        let hint = |row: i32, text: &str| {
            let label = ui::Label::new(text);
            label.set_position(middle + 2, y + row);
            label.set_size(width, 18);
            label.set_font_size(12);
            label.set_text_color(tc.text_secondary);
            parent.add(&label);
        };
        let field = |row: i32, width: u32| {
            let field = ui::TextField::new();
            field.set_position(middle, y + row);
            field.set_size(width, 30);
            field.set_font_size(13);
            parent.add(&field);
            field
        };
        let list = |row: i32, items: &str| {
            let list = ui::DropDown::new(items);
            list.set_position(middle, y + row);
            list.set_size(width, 30);
            parent.add(&list);
            list
        };

        name(0, t("Provider"));
        let provider = list(0, "OpenAI|Anthropic (Claude)");
        name(42, t("API Key"));
        let key = field(42, width);
        key.set_password_mode(true);
        hint(74, t("Kept in your keyring."));
        name(100, t("Model"));
        let model = list(100, "");
        name(142, t("Max Tokens"));
        let tokens = field(142, 120);
        name(184, t("Endpoint"));
        let endpoint = field(184, width);
        endpoint.set_placeholder(t("Leave empty for default"));

        let form = Self { provider, key, model, tokens, endpoint };
        provider.on_selection_changed(move |_| {
            let provider = form.provider();
            form.offer_models(provider, provider.default_model());
        });
        form
    }

    pub fn fill(&self, config: &AiConfig) {
        let index = matches!(config.provider, AiProvider::Anthropic) as u32;
        self.provider.set_selected_index(index);
        self.offer_models(config.provider, &config.model);
        self.key.set_text(&config.api_key);
        self.tokens.set_text(&format!("{}", config.max_tokens));
        self.endpoint.set_text(&config.custom_endpoint);
    }

    pub fn read(&self) -> AiConfig {
        let provider = self.provider();
        let chosen = self.model.selected_index() as usize;
        // The entry behind the known ones is the model in use.
        let model = provider.models().get(chosen).map(|m| String::from(*m))
            .unwrap_or_else(|| crate::app().ai_client.config.model.clone());
        let defaults = AiConfig::defaults();
        AiConfig {
            provider,
            api_key: text(&self.key),
            model,
            max_tokens: text(&self.tokens).parse().ok().filter(|n| *n > 0).unwrap_or(defaults.max_tokens),
            custom_endpoint: text(&self.endpoint),
            ..defaults
        }
    }

    fn provider(&self) -> AiProvider {
        match self.provider.selected_index() {
            1 => AiProvider::Anthropic,
            _ => AiProvider::OpenAI,
        }
    }

    fn offer_models(&self, provider: AiProvider, model: &str) {
        let mut models = provider.models().to_vec();
        let index = models.iter().position(|m| *m == model).unwrap_or(models.len());
        if index == models.len() {
            models.push(model);
        }
        self.model.set_items(&models.join("|"));
        self.model.set_selected_index(index as u32);
    }
}

pub fn text(field: &ui::TextField) -> String {
    let mut buf = [0u8; 512];
    let len = (field.get_text(&mut buf) as usize).min(buf.len());
    String::from(core::str::from_utf8(&buf[..len]).unwrap_or("").trim())
}

/// Takes the settings over into the running program.
pub fn apply(config: &AiConfig) {
    config.save();
    let s = crate::app();
    s.ai_client.config = AiConfig::load();
    s.ai_panel
        .set_provider(s.ai_client.config.provider, s.ai_client.config.is_configured());
}

pub fn show() {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("AI Assistant Settings"), -1, -1, DLG_W, DLG_H);
    win.set_modal(&crate::app().main_window());

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_BOTTOM);
    bar.set_size(DLG_W, 52);
    bar.set_color(tc.window_bg);
    win.add(&bar);
    let button = |text: &str, x: i32, width: u32| {
        let button = ui::Button::new(text);
        button.set_position(x, 9);
        button.set_size(width, 32);
        bar.add(&button);
        button
    };
    let btn_test = button(t("Test Connection"), 24, 150);
    let btn_cancel = button(t("Cancel"), DLG_W as i32 - 24 - 96 - 8 - 96, 96);
    let btn_save = button(t("Save"), DLG_W as i32 - 24 - 96, 96);
    btn_save.set_color(tc.accent);

    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.window_bg);
    win.add(&content);
    let form = AiForm::new(&content, 24, 150, DLG_W - 174, 20);
    form.fill(&AiConfig::load());

    let status = ui::Label::new("");
    status.set_position(24, 250);
    status.set_size(DLG_W - 48, 20);
    status.set_font_size(12);
    status.set_text_color(tc.text_secondary);
    content.add(&status);

    let (window, status) = (win.id(), status.id());
    btn_save.on_click(move |_| {
        apply(&form.read());
        ui::Window::from_id(window).destroy();
    });
    btn_cancel.on_click(move |_| ui::Window::from_id(window).destroy());
    btn_test.on_click(move |_| {
        let (text, color) = test(form.read());
        let status = ui::Control::from_id(status);
        status.set_text(&text);
        status.set_text_color(color);
    });
}

/// Asks for a word with the settings as they stand in the form.
fn test(config: AiConfig) -> (String, u32) {
    let tc = ui::theme::colors();
    if !config.is_configured() {
        return (String::from(t("Enter an API key first")), tc.warning);
    }
    let name = config.provider.display_name();
    let mut client = AiClient { config, history: alloc::vec::Vec::new(), is_requesting: false };
    match client.chat("Say 'ok'") {
        Ok(_) => (tf("{} answers.", &[&name]), tc.success),
        Err(error) => (error.chars().take(72).collect(), tc.destructive),
    }
}
