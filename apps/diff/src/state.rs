//! The two files, their comparison, and the controls of the window. Undo and
//! redo keep copies of the lines.

use anyos_std::{String, Vec};
use libanyui_client as anyui;

use crate::compare::{DiffHunk, DiffLine};
use crate::syntax::SyntaxLang;
use crate::theme::ColorTheme;
use crate::view::recompute;

pub(crate) struct UndoState {
    left_lines: Vec<String>,
    right_lines: Vec<String>,
    left_modified: bool,
    right_modified: bool,
}

pub(crate) struct AppState {
    pub(crate) win: anyui::Window,
    pub(crate) grid: anyui::DataGrid,
    pub(crate) stats_label: anyui::Label,
    pub(crate) status_label: anyui::Label,
    pub(crate) hunk_label: anyui::Label,

    pub(crate) left_lines: Vec<String>,
    pub(crate) right_lines: Vec<String>,
    pub(crate) left_path: String,
    pub(crate) right_path: String,
    pub(crate) diff_lines: Vec<DiffLine>,
    pub(crate) hunks: Vec<DiffHunk>,
    pub(crate) current_hunk: usize,
    pub(crate) num_added: usize,
    pub(crate) num_deleted: usize,
    pub(crate) num_changed: usize,

    // Merge/edit/save state
    pub(crate) left_modified: bool,
    pub(crate) right_modified: bool,

    // Undo/Redo
    pub(crate) undo_stack: Vec<UndoState>,
    pub(crate) redo_stack: Vec<UndoState>,

    // Filters
    pub(crate) ignore_whitespace: bool,
    pub(crate) ignore_blank_lines: bool,
    pub(crate) ignore_comments: bool,
    pub(crate) text_filter: String,

    // Edit panel widgets
    pub(crate) edit_panel: anyui::View,
    pub(crate) edit_left_field: anyui::TextField,
    pub(crate) edit_right_field: anyui::TextField,
    pub(crate) editing_row: Option<usize>,

    // Search state
    pub(crate) search_panel: anyui::View,
    pub(crate) search_field: anyui::TextField,
    pub(crate) search_active: bool,
    pub(crate) search_matches: Vec<usize>,
    pub(crate) search_current: usize,

    // Go to line panel
    pub(crate) goto_panel: anyui::View,
    pub(crate) goto_field: anyui::TextField,
    pub(crate) goto_active: bool,

    // Fullscreen
    pub(crate) fullscreen: bool,
    pub(crate) pre_fullscreen_size: (u32, u32),
    pub(crate) pre_fullscreen_pos: (i32, i32),

    // Color theme
    pub(crate) theme: ColorTheme,

    // Syntax highlighting
    pub(crate) left_lang: SyntaxLang,
    pub(crate) right_lang: SyntaxLang,

    // CLI options
    pub(crate) left_label: String,
    pub(crate) right_label: String,
    pub(crate) output_path: String,
    pub(crate) auto_compare: bool,

    // File info bar
    pub(crate) left_info_label: anyui::Label,
    pub(crate) right_info_label: anyui::Label,

    // Tab width
    pub(crate) tab_width: usize,

    // Font size
    pub(crate) font_size: u32,

    // Whitespace visualization
    pub(crate) show_whitespace: bool,
}

pub(crate) static mut APP: Option<AppState> = None;

pub(crate) fn app() -> &'static mut AppState {
    unsafe { APP.as_mut().unwrap() }
}

const MAX_UNDO: usize = 50;

pub(crate) fn push_undo() {
    let s = app();
    s.undo_stack.push(UndoState {
        left_lines: s.left_lines.clone(),
        right_lines: s.right_lines.clone(),
        left_modified: s.left_modified,
        right_modified: s.right_modified,
    });
    if s.undo_stack.len() > MAX_UNDO {
        s.undo_stack.remove(0);
    }
    s.redo_stack.clear();
}

pub(crate) fn undo() {
    let s = app();
    if s.undo_stack.is_empty() {
        return;
    }
    s.redo_stack.push(UndoState {
        left_lines: s.left_lines.clone(),
        right_lines: s.right_lines.clone(),
        left_modified: s.left_modified,
        right_modified: s.right_modified,
    });
    let state = s.undo_stack.pop().unwrap();
    s.left_lines = state.left_lines;
    s.right_lines = state.right_lines;
    s.left_modified = state.left_modified;
    s.right_modified = state.right_modified;
    recompute();
}

pub(crate) fn redo() {
    let s = app();
    if s.redo_stack.is_empty() {
        return;
    }
    s.undo_stack.push(UndoState {
        left_lines: s.left_lines.clone(),
        right_lines: s.right_lines.clone(),
        left_modified: s.left_modified,
        right_modified: s.right_modified,
    });
    let state = s.redo_stack.pop().unwrap();
    s.left_lines = state.left_lines;
    s.right_lines = state.right_lines;
    s.left_modified = state.left_modified;
    s.right_modified = state.right_modified;
    recompute();
}
