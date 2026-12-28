//! Takes changes back.

use anyos_std::{String, Vec};

use crate::editor::Editor;

#[derive(Clone)]
pub(crate) enum UndoAction {
    InsertChar { row: usize, col: usize, ch: u8 },
    DeleteChar { row: usize, col: usize, ch: u8 },
    InsertLine { row: usize, content: String },
    DeleteLine { row: usize, content: String },
    SplitLine { row: usize, col: usize },
    JoinLine { row: usize, trailing: String },
    ReplaceLine { row: usize, old: String },
    Batch { actions: Vec<UndoAction> },
}

impl Editor {
    pub(crate) fn push_undo(&mut self, action: UndoAction) {
        self.undo_stack.push(action);
        // Limit undo stack
        if self.undo_stack.len() > 1000 {
            self.undo_stack.remove(0);
        }
    }

    pub(crate) fn undo(&mut self) {
        let action = match self.undo_stack.pop() {
            Some(a) => a,
            None => {
                self.set_message("Already at oldest change");
                return;
            }
        };
        self.apply_undo(action);
    }

    fn apply_undo(&mut self, action: UndoAction) {
        match action {
            UndoAction::InsertChar { row, col, .. } => {
                // Undo an insert = delete
                if row < self.lines.len() && col < self.lines[row].len() {
                    self.lines[row].remove(col);
                }
                self.cy = row;
                self.cx = col;
            }
            UndoAction::DeleteChar { row, col, ch } => {
                // Undo a delete = re-insert
                if row < self.lines.len() {
                    if col <= self.lines[row].len() {
                        self.lines[row].insert(col, ch as char);
                    }
                }
                self.cy = row;
                self.cx = col;
            }
            UndoAction::InsertLine { row, .. } => {
                // Undo line insertion = delete it
                if row < self.lines.len() {
                    self.lines.remove(row);
                }
                if self.lines.is_empty() {
                    self.lines.push(String::new());
                }
                self.cy = if row > 0 { row - 1 } else { 0 };
                self.clamp_cx();
            }
            UndoAction::DeleteLine { row, content } => {
                // Undo line deletion = re-insert
                if row <= self.lines.len() {
                    self.lines.insert(row, content);
                }
                self.cy = row;
                self.cx = 0;
            }
            UndoAction::SplitLine { row, col } => {
                // Undo split = join
                if row + 1 < self.lines.len() {
                    let next = self.lines.remove(row + 1);
                    self.lines[row].push_str(&next);
                }
                self.cy = row;
                self.cx = col;
            }
            UndoAction::JoinLine { row, trailing } => {
                // Undo join = re-split
                if row < self.lines.len() {
                    let line = &self.lines[row];
                    let split_at = line.len() - trailing.len();
                    let rest = String::from(&self.lines[row][split_at..]);
                    self.lines[row].truncate(split_at);
                    self.lines.insert(row + 1, rest);
                }
                self.cy = row;
                self.clamp_cx();
            }
            UndoAction::ReplaceLine { row, old } => {
                if row < self.lines.len() {
                    self.lines[row] = old;
                }
                self.cy = row;
                self.clamp_cx();
            }
            UndoAction::Batch { actions } => {
                // Undo batch in reverse order
                for a in actions.into_iter().rev() {
                    self.apply_undo(a);
                }
            }
        }
        self.modified = true;
        self.needs_redraw = true;
    }
}
