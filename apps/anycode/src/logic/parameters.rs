//! The parameters of the function that is being called, above the caret.
use super::assist;
use super::lsp::{Context, Request, Signature};
use crate::app;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Default)]
pub struct Parameters {
    /// Empty while nothing is shown.
    list: Vec<Signature>,
    shown: usize,
    /// The user has chosen one of several.
    chosen: bool,
    /// The place that was asked about last.
    asked: Option<(String, u32, u32)>,
    /// When the text lost the keys.
    left: Option<u32>,
}

/// A click on the card takes the keys from the text for a moment.
const AWAY: u32 = 1000;

fn place() -> Option<(String, u32, u32)> {
    let s = app();
    let file = s.file_mgr.active_file()?.path.clone();
    let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
    Some((file, line, column))
}

pub fn is_open() -> bool {
    !app().parameters.list.is_empty()
}

/// Asks about the call around the caret. False without a server.
pub fn ask() -> bool {
    app().parameters.asked = place();
    assist::request(Request::Signature)
}

pub fn hide() {
    let s = app();
    if is_open() {
        s.parameters = Parameters::default();
        s.editor_view.parameter_hint.hide();
    }
}

/// The caret has moved or another file is shown.
pub fn follow() {
    if !is_open() {
        return;
    }
    let s = app();
    let here = place();
    let same_file = matches!((&here, &s.parameters.asked), (Some(a), Some(b)) if a.0 == b.0);
    let focused = s.editor_view.editor_widget(s.file_mgr.active).is_some_and(|e| e.has_focus());
    let now = anyos_std::sys::uptime_ms();
    let left = if focused { None } else { s.parameters.left.or(Some(now)) };
    s.parameters.left = left;
    if !same_file || left.is_some_and(|at| now.wrapping_sub(at) > AWAY) {
        hide();
    } else if focused && here != s.parameters.asked && !ask() {
        hide();
    }
}

pub fn arrived(context: &Context, list: Vec<Signature>, active: usize) {
    let s = app();
    let here = place();
    if here != Some((context.path.clone(), context.position.line, context.position.column)) {
        return;
    }
    if list.is_empty() {
        hide();
        return;
    }
    let same = s.parameters.list.len() == list.len()
        && s.parameters.list.iter().zip(&list).all(|(a, b)| a.label == b.label);
    if !(same && s.parameters.chosen) {
        s.parameters.shown = active.min(list.len() - 1);
        s.parameters.chosen = false;
    }
    s.parameters.list = list;
    show();
}

/// Shows the next function of the same name.
pub fn next() {
    let p = &mut app().parameters;
    if p.list.len() > 1 {
        p.shown = (p.shown + 1) % p.list.len();
        p.chosen = true;
        show();
    }
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.focus();
    }
}

fn show() {
    let s = app();
    let p = &s.parameters;
    if let (Some(signature), Some(editor)) = (p.list.get(p.shown), s.editor_view.editor_widget(s.file_mgr.active)) {
        s.editor_view.parameter_hint.show(editor, &s.editor_view.panel, signature, (p.shown + 1, p.list.len()));
    }
}
