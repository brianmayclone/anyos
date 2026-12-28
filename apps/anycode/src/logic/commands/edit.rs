//! The active text: suggestions, going to a place, and changes to lines.
use alloc::string::String;
use alloc::vec;

use crate::app;
use crate::logic::{assist, intellisense, lsp, side_editor, suggest};
use crate::util::path;
use super::{open_file, schedule_live_check, update_status};

pub fn show_completion_list() {
    let s = app();
    if assist::request(lsp::Request::Completion) {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };

    let mut set = intellisense::completions_for_cursor(
        &file_path,
        &text,
        row,
        col,
        &s.symbol_index,
        s.current_project.as_ref(),
    );
    // The user's own ones stand first.
    if !set.prefix.is_empty() {
        let language = crate::logic::language::language_for_filename(path::basename(&file_path)).id.display_name();
        let typed = set.prefix.to_lowercase();
        let mut own = alloc::vec::Vec::new();
        crate::logic::snippets::offer(&s.config.snippets, &[], language, &mut own);
        let own = own.into_iter().filter(|c| c.label.to_lowercase().starts_with(&typed));
        set.items.splice(0..0, own.map(|c| intellisense::CompletionItem { label: c.label, insert_text: c.insert, detail: c.detail }));
    }
    if set.items.is_empty() {
        s.editor_view.hide_completions();
        s.status.set_analysis_status("No suggestions");
        return;
    }

    let detail = String::from(
        set.items
            .first()
            .map(|item| item.detail.as_str())
            .unwrap_or(""),
    );
    s.active_completions = set.items;
    s.active_completion_prefix = set.prefix;
    s.assist.offer = assist::Offer::Nothing;
    let (icon, tint) = suggest::icon(0);
    let rows: alloc::vec::Vec<_> = s
        .active_completions
        .iter()
        .map(|item| (icon, tint, item.label.as_str()))
        .collect();
    s.editor_view
        .show_completions(s.file_mgr.active, &rows, &detail);
    s.status.set_analysis_status(&anyos_std::i18n::tf("{} suggestions", &[&(s.active_completions.len())]));
}

pub fn accept_completion(index: usize) {
    let s = app();
    if assist::accept(index) {
        return;
    }
    if s.file_mgr.count() == 0 || index >= s.active_completions.len() {
        return;
    }

    let word = s.active_completions[index].insert_text.clone();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        let (row, column) = editor.cursor();
        let start = column.saturating_sub(s.active_completion_prefix.len() as u32);
        assist::insert_snippet(s.file_mgr.active, (row, start), (row, column), &word);
        editor.focus();
    }
    s.editor_view.hide_completions();
    s.active_completions.clear();
    s.active_completion_prefix.clear();
    schedule_live_check(s.file_mgr.active);
}

pub fn update_completion_detail(index: usize) {
    let s = app();
    if let Some(detail) = assist::detail(index) {
        s.editor_view.set_completion_detail(&detail);
        return;
    }
    if let Some(item) = s.active_completions.get(index) {
        s.editor_view.set_completion_detail(&item.detail);
    }
}

pub fn maybe_show_auto_completion(editor_index: usize) {
    let s = app();
    // Undoing or pasting is no typing.
    let key = crate::anyui::get_key_info();
    if key.ctrl() && (key.char_code as u8).is_ascii_alphabetic() {
        assist::hide_offer();
        return;
    }
    if editor_index != s.file_mgr.active || assist::typed() {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    if intellisense::should_auto_popup(&file_path, &text, row, col) {
        show_completion_list();
    }
}

pub fn update_editor_hover() {
    let s = app();
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    let hover = intellisense::hover_for_cursor(&file_path, &text, row, col, &s.symbol_index);
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.set_tooltip(&hover);
    }
}

pub fn go_to_definition_at_cursor() {
    side_editor::lead();
    let s = app();
    if assist::request(lsp::Request::Definition) {
        return;
    }
    let (file_path, text, row, col) = match active_editor_context() {
        Some(ctx) => ctx,
        None => return,
    };
    let word = intellisense::word_at_cursor(&text, row, col);
    if word.is_empty() {
        s.status.set_analysis_status("No symbol under cursor");
        return;
    }
    let Some(symbol) = intellisense::best_symbol_for_word(&file_path, &word, &s.symbol_index)
    else {
        s.status
            .set_analysis_status(&anyos_std::i18n::tf("No definition found for {}", &[&word]));
        return;
    };

    let target_name = symbol.name.clone();
    let target_path = symbol.file_path.clone();
    let target_line = symbol.line;
    open_file(&target_path);
    if let Some(editor) = app().editor_view.editor_widget(app().file_mgr.active) {
        editor.set_cursor(target_line, 0);
        editor.ensure_line_visible(target_line);
    }
    app().status.set_analysis_status(&anyos_std::i18n::tf("Definition: {} in {}", &[&target_name, &(path::basename(&target_path))]));
}

pub fn go_to_implementation() {
    if !assist::request(lsp::Request::Implementation) {
        assist::no_server();
    }
}

/// Keeps the place of the caret for Back and Forward.
pub fn note_place() {
    let s = app();
    let index = s.file_mgr.active;
    if let Some(file) = s.file_mgr.active_file().filter(|f| !f.is_untitled && s.editor_view.is_text_editor(index)) {
        let (line, column) = s.editor_view.get_cursor(index);
        s.places.seen(&file.path, line, column);
    }
    s.editor_view.set_ways(s.places.can_go(true), s.places.can_go(false));
}

/// Goes to the place where the user was before, or on again.
pub fn go_back(back: bool) {
    note_place();
    let s = app();
    s.places.retain(|file| s.file_mgr.find_open(file).is_some() || path::exists(file));
    if let Some(place) = s.places.go(back) {
        // Opening the place must not count as a jump of its own.
        let places = core::mem::take(&mut s.places);
        assist::open_at(&place.path, lsp::Position { line: place.line, column: place.column });
        app().places = places;
        note_place();
    }
}

/// Changes the lines at the caret, as the keys in the text do.
pub fn edit_lines(command: libanyui_client::LineCommand) {
    if let Some(editor) = side_editor::active_text() {
        if editor.edit_lines(command) {
            side_editor::changed(editor);
        }
        editor.focus();
    }
}

/// Adds carets to write in several places at once.
pub fn add_carets(command: libanyui_client::CaretCommand) {
    if let Some(editor) = side_editor::active_text() {
        editor.add_carets(command);
        editor.focus();
    }
}

pub fn fold_block_at_cursor() {
    if let Some(editor) = side_editor::active_text() {
        editor.toggle_fold_at_cursor();
        editor.focus();
    }
}

/// Takes the last change back, or makes it again with `forward`.
pub fn editor_undo(forward: bool) {
    if crate::logic::design::has_keys() {
        return if forward { crate::logic::design::redo() } else { crate::logic::design::undo() };
    }
    if let Some(editor) = side_editor::active_text() {
        if if forward { editor.redo() } else { editor.undo() } {
            side_editor::changed(editor);
        }
        editor.focus();
    }
}

pub fn editor_cut() {
    if crate::logic::design::has_keys() {
        return crate::logic::design::cut();
    }
    if let Some(editor) = side_editor::active_text() {
        editor.cut();
    }
}

pub fn editor_copy() {
    if crate::logic::design::has_keys() {
        crate::logic::design::copy();
        return;
    }
    if let Some(editor) = side_editor::active_text() {
        editor.copy();
    }
}

pub fn editor_paste() {
    if crate::logic::design::has_keys() {
        return crate::logic::design::paste();
    }
    if let Some(editor) = side_editor::active_text() {
        editor.paste();
    }
}

pub fn editor_select_all() {
    if crate::logic::design::has_keys() {
        return crate::logic::design::select_all();
    }
    if let Some(editor) = side_editor::active_text() {
        editor.select_all();
    }
}

fn active_editor_context() -> Option<(String, String, u32, u32)> {
    let s = app();
    let file = s.file_mgr.active_file()?;
    let mut buf = vec![0u8; 128 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    let text = core::str::from_utf8(&buf[..len as usize]).ok()?;
    let (row, col) = s.editor_view.get_cursor(s.file_mgr.active);
    Some((file.path.clone(), String::from(text), row, col))
}

pub(in crate::logic) fn jump_to_text_in_active_editor(needle: &str) {
    let s = app();
    let mut buf = vec![0u8; 128 * 1024];
    let len = s.editor_view.get_editor_text(s.file_mgr.active, &mut buf);
    let Ok(text) = core::str::from_utf8(&buf[..len as usize]) else {
        return;
    };
    let mut lines = text.split('\n').enumerate();
    if let Some((mut line, _)) = lines.find(|(_, l)| l.contains(needle)) {
        // Ready to type when the function is empty.
        let mut column = 0;
        if let Some((_, empty)) = lines.next().filter(|(_, l)| l.trim().is_empty()) {
            line += 1;
            column = empty.len() as u32;
        }
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.set_cursor(line as u32, column);
            editor.ensure_line_visible(line as u32);
            editor.focus();
        }
    }
    update_status();
}

/// Settings and project rules in all open editors.
pub fn apply_editor_config() {
    let s = app();
    s.side_editor_view.apply_config(&s.config, &s.side_file_mgr);
    s.editor_view.apply_config(&s.config, &s.file_mgr);
}

pub fn toggle_word_wrap() {
    let s = app();
    s.config.word_wrap = !s.config.word_wrap;
    s.config.save();
    apply_editor_config();
}

pub fn toggle_block_headings() {
    let s = app();
    s.config.block_headings = !s.config.block_headings;
    s.config.save();
    apply_editor_config();
}

pub fn toggle_inline_hints() {
    let s = app();
    s.config.inline_hints = !s.config.inline_hints;
    s.config.save();
    crate::logic::assist::show_hints(s.config.inline_hints);
}

pub fn toggle_uses() {
    let s = app();
    s.config.show_uses = !s.config.show_uses;
    s.config.save();
    crate::logic::assist::hurry();
    crate::logic::debugging::refresh_marks();
}

pub fn toggle_blanks() {
    let s = app();
    s.config.show_blanks = !s.config.show_blanks;
    s.config.save();
    apply_editor_config();
}
