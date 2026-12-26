//! How much of a text is seen and chosen: size of the letters, folded blocks,
//! growing selections and tabs that come back.
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client::{TextEditor, Widget};

use super::{assist, commands, config::Config, line_changes, lsp::Position, side_editor, widen};
use crate::app;

/// Closed tabs that can come back.
const REMEMBERED: usize = 30;

type Selection = [(u32, u32); 2];

#[derive(Default)]
pub struct TextView {
    /// The editor and what was selected in it before each step.
    steps: (u32, Vec<Selection>),
    /// Files and the caret in them, the last one at the end.
    closed: Vec<(String, u32, u32)>,
}

/// Commands of the menu and the palette.
pub fn run(id: u32) {
    match id {
        266 => reopen(),
        267 => commands::fold_block_at_cursor(),
        268 => fold_all(true),
        269 => fold_all(false),
        270 => zoom(1),
        271 => zoom(-1),
        272 => zoom(0),
        273 => grow(),
        274 => shrink(),
        275 => line_changes::go(false),
        276 => line_changes::go(true),
        277 => line_changes::take_back(),
        278 => super::debugging::jump_to_cursor(),
        279 => super::debugging::add_function(),
        280 => super::tidy::organize_imports(),
        _ => {}
    }
}

// ── Letters ────────────────────────────────────────────────────

/// Makes the letters larger or smaller, 0 as they are at first.
pub fn zoom(step: i32) {
    let config = &mut app().config;
    let usual = Config::defaults();
    let size = if step == 0 { usual.font_size } else { config.font_size.saturating_add_signed(step).clamp(9, 40) };
    if size == config.font_size && step != 0 {
        return;
    }
    config.line_height = if size == usual.font_size { usual.line_height } else { (size * usual.line_height).div_ceil(usual.font_size) };
    config.font_size = size;
    config.save();
    commands::apply_editor_config();
    app().status.set_analysis_status(&tf("Text size {}", &[&size]));
}

fn fold_all(fold: bool) {
    if let Some(editor) = side_editor::active_text() {
        editor.fold_all(fold);
        editor.focus();
    }
}

// ── Selection ──────────────────────────────────────────────────

fn offset(text: &[u8], (row, column): (u32, u32)) -> usize {
    let start = match row {
        0 => 0,
        row => text.iter().enumerate().filter(|(_, b)| **b == b'\n').nth(row as usize - 1).map_or(text.len(), |(i, _)| i + 1),
    };
    (start + column as usize).min(text.len())
}

fn place(text: &[u8], at: usize) -> (u32, u32) {
    let row = text[..at].iter().filter(|b| **b == b'\n').count();
    let start = text[..at].iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    (row as u32, (at - start) as u32)
}

fn grow() {
    let Some(editor) = side_editor::active_text() else { return };
    let Some(text) = editor.text_bytes() else { return };
    let now = editor.selection();
    let (from, to) = widen::widen(&text, (offset(&text, now[0]), offset(&text, now[1])));
    let next = [place(&text, from), place(&text, to)];
    if next == now {
        return;
    }
    let steps = &mut app().text_view.steps;
    if steps.0 != editor.id() || !steps.1.last().is_some_and(|last| inside(last, &now)) {
        *steps = (editor.id(), Vec::new());
    }
    steps.1.push(now);
    editor.select(next[0], next[1]);
}

fn inside(small: &Selection, large: &Selection) -> bool {
    small != large && large[0] <= small[0] && small[1] <= large[1]
}

fn shrink() {
    let Some(editor) = side_editor::active_text() else { return };
    let steps = &mut app().text_view.steps;
    let last = if steps.0 == editor.id() { steps.1.pop() } else { None };
    match last.filter(|last| inside(last, &editor.selection())) {
        Some([from, to]) => editor.select(from, to),
        None => steps.1.clear(),
    }
}

// ── Closed tabs ────────────────────────────────────────────────

/// Called before the tab goes.
pub fn closing(index: usize) {
    let s = app();
    let Some(file) = s.file_mgr.files.get(index).filter(|f| !f.is_untitled) else { return };
    let (line, column) = s.editor_view.editor_widget(index).map_or((0, 0), TextEditor::cursor);
    let closed = &mut s.text_view.closed;
    closed.retain(|c| c.0 != file.path);
    closed.push((file.path.clone(), line, column));
    if closed.len() > REMEMBERED {
        closed.remove(0);
    }
}

/// Another project has its own tabs.
pub fn forget() {
    app().text_view = TextView::default();
}

fn reopen() {
    while let Some((file, line, column)) = app().text_view.closed.pop() {
        if app().file_mgr.find_open(&file).is_none() && crate::util::path::exists(&file) {
            return assist::open_at(&file, Position { line, column });
        }
    }
    app().status.set_analysis_status(t("No closed tab is left"));
}
