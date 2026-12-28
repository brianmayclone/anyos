//! The questions to the assistant and what they say about the code.
use alloc::format;
use alloc::string::String;
use alloc::vec;

use crate::app;
use crate::logic::{ai, language};
use crate::util::path;
use super::switch_sidebar_view;

/// Send a chat message to the AI.
pub fn ai_chat() {
    let s = app();
    let input = s.ai_panel.get_input();
    if input.is_empty() {
        return;
    }
    s.ai_panel.clear_input();
    s.ai_panel.append_user_message(&input);
    s.ai_panel.set_status(anyos_std::i18n::t("Thinking..."));

    match s.ai_client.chat(&input) {
        Ok(response) => {
            s.ai_panel.append_ai_response(&response);
            s.ai_panel.set_status("");
        }
        Err(err) => {
            s.ai_panel.append_error(&err);
            s.ai_panel.set_status(anyos_std::i18n::t("Error"));
        }
    }
}

/// Execute an AI code action on the current editor content.
pub fn ai_action(action: ai::CodeAction) {
    let s = app();

    // Get current file content (or selection — full file for now)
    if s.file_mgr.count() == 0 {
        s.ai_panel.append_error(anyos_std::i18n::t("No file open."));
        return;
    }

    let active_path = s.file_mgr.active_file().unwrap().path.clone();
    let filename = path::basename(&active_path);
    let lang = language::language_for_filename(filename);

    let mut buf = vec![0u8; 64 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    if len == 0 {
        s.ai_panel.append_error(anyos_std::i18n::t("Editor is empty."));
        return;
    }

    let code = match core::str::from_utf8(&buf[..len as usize]) {
        Ok(s) => s,
        Err(_) => {
            s.ai_panel.append_error(anyos_std::i18n::t("Invalid UTF-8 in editor."));
            return;
        }
    };

    // Switch to AI panel
    switch_sidebar_view(5);
    s.ai_panel.set_status(anyos_std::i18n::t("Thinking..."));

    let diagnostics = ai_diagnostics_context(&active_path);
    let symbols = ai_symbols_context(&active_path);
    let project = s
        .current_project
        .as_ref()
        .map(|p| format!("{} ({})", p.name, p.display_context()))
        .unwrap_or_default();

    match s.ai_client.code_action_with_context(ai::AiCodeContext {
        action,
        code,
        language: lang.id.display_name(),
        file_path: &active_path,
        diagnostics: &diagnostics,
        symbols: &symbols,
        project: &project,
    }) {
        Ok(response) => {
            s.ai_panel
                .append_user_message(&format!("[{}] {}", action.label(), filename));
            s.ai_panel.append_ai_response(&response);
            s.ai_panel.set_status("");
        }
        Err(err) => {
            s.ai_panel.append_error(&err);
            s.ai_panel.set_status(anyos_std::i18n::t("Error"));
        }
    }
}

fn ai_diagnostics_context(file_path: &str) -> String {
    let s = app();
    let mut out = String::new();
    for diag in s.diagnostics.for_file(file_path).into_iter().take(20) {
        if !out.is_empty() {
            out.push('\n');
        }
        let code = diag.code.as_deref().unwrap_or("");
        out.push_str(&format!(
            "{}:{}:{} [{} {}] {}",
            path::basename(&diag.file_path),
            diag.line,
            diag.column,
            diag.source,
            code,
            diag.message
        ));
    }
    out
}

fn ai_symbols_context(file_path: &str) -> String {
    let s = app();
    let mut out = String::new();
    for symbol in s
        .symbol_index
        .symbols
        .iter()
        .filter(|symbol| symbol.file_path == file_path)
        .take(40)
    {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!(
            "{} {} at line {}",
            symbol.kind.label(),
            symbol.name,
            symbol.line + 1
        ));
    }
    out
}

/// Makes a snippet of the selected text.
pub fn snippet_from_selection() {
    let s = app();
    let active = s.file_mgr.active;
    let text = s.editor_view.editor_widget(active).map(|e| e.selected_text()).unwrap_or_default();
    if text.trim().is_empty() {
        s.status.set_analysis_status(anyos_std::i18n::t("Select the code for the snippet first"));
        return;
    }
    let language = s.file_mgr.active_file().map(|f| crate::logic::language::language_for_filename(path::basename(&f.path)));
    crate::ui::snippets_window::show(Some(crate::logic::snippets::Snippet {
        language: language.map_or("", |l| l.id.display_name()).into(),
        body: crate::logic::snippets::from_selection(&text),
        ..Default::default()
    }));
}

/// Open the AI settings dialog.
pub fn ai_settings() {
    crate::ui::ai_settings_dialog::show();
}
