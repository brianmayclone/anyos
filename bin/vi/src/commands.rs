//! Commands after the colon, also replacing in the whole text.

use anyos_std::{Vec, format};

use crate::editor::Editor;
use crate::undo::UndoAction;

impl Editor {
    pub(crate) fn execute_command(&mut self) {
        let cmd = self.cmd_buf.clone();
        self.cmd_buf.clear();

        let cmd = cmd.trim();
        if cmd.is_empty() {
            return;
        }

        if cmd == "q" {
            if self.modified {
                self.set_error("No write since last change (add ! to override)");
            } else {
                self.running = false;
            }
        } else if cmd == "q!" {
            self.running = false;
        } else if cmd == "w" {
            self.save_file(None);
        } else if cmd.starts_with("w ") {
            let path = cmd[2..].trim();
            if !path.is_empty() {
                self.save_file(Some(path));
            }
        } else if cmd == "wq" || cmd == "x" {
            if self.save_file(None) {
                self.running = false;
            }
        } else if cmd.starts_with("e ") {
            let path = cmd[2..].trim();
            if !path.is_empty() {
                self.load_file(path);
                self.undo_stack.clear();
            }
        } else if cmd.starts_with('%') && cmd.contains("s/") {
            self.substitute_command(cmd);
        } else if let Ok(line_num) = cmd.parse::<usize>() {
            // Go to line
            if line_num > 0 && line_num <= self.lines.len() {
                self.cy = line_num - 1;
                self.cx = 0;
                self.ensure_cursor_visible();
                self.needs_redraw = true;
            } else {
                self.set_error("Invalid line number");
            }
        } else {
            self.set_error(&format!("Not a command: {}", cmd));
        }
    }

    fn substitute_command(&mut self, cmd: &str) {
        // Parse :%s/old/new/g
        let rest = if cmd.starts_with("%s/") {
            &cmd[3..]
        } else if cmd.starts_with("%s!") {
            // Support alternate delimiter
            &cmd[3..]
        } else {
            self.set_error("Invalid substitute command");
            return;
        };

        let delim = '/';
        let parts: Vec<&str> = rest.splitn(3, delim).collect();
        if parts.len() < 2 {
            self.set_error("Invalid substitute command");
            return;
        }

        let old_pat = parts[0];
        let new_pat = parts[1];
        let _flags = if parts.len() > 1 {
            parts.get(2).unwrap_or(&"")
        } else {
            &""
        };

        if old_pat.is_empty() {
            self.set_error("Empty search pattern");
            return;
        }

        let mut total = 0u32;
        let mut batch = Vec::new();
        for i in 0..self.lines.len() {
            if self.lines[i].contains(old_pat) {
                let old = self.lines[i].clone();
                let new_line = self.lines[i].replace(old_pat, new_pat);
                // Count occurrences
                let count = old.matches(old_pat).count() as u32;
                total += count;
                self.lines[i] = new_line;
                batch.push(UndoAction::ReplaceLine { row: i, old });
            }
        }
        if !batch.is_empty() {
            self.push_undo(UndoAction::Batch { actions: batch });
            self.modified = true;
            self.needs_redraw = true;
        }
        self.set_message(&format!("{} substitution(s)", total));
    }
}
