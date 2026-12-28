//! Draws the text, the status bar and the command line.

use anyos_std::format;

use crate::editor::{Editor, Mode};
use crate::terminal::GUTTER_WIDTH;

impl Editor {
    pub(crate) fn render(&mut self) {
        if !self.needs_redraw {
            return;
        }
        self.needs_redraw = false;

        // Render text lines using absolute cursor positioning (no \n to avoid scroll)
        for screen_row in 0..self.edit_rows {
            // Move to row (1-indexed), column 1
            anyos_std::print!("\x1B[{};1H", screen_row + 1);
            let file_row = self.scroll_row + screen_row;
            if file_row < self.lines.len() {
                // Line number (1-indexed)
                let num = file_row + 1;
                anyos_std::print!("\x1B[33m{:>4} \x1B[0m", num);

                // Line content (truncate to fit)
                let line = &self.lines[file_row];
                let display_len = line.len().min(self.text_cols());
                anyos_std::print!("{}", &line[..display_len]);
            } else {
                // Past end of file — show tilde
                anyos_std::print!("\x1B[34m~\x1B[0m");
            }
            // Clear rest of line
            anyos_std::print!("\x1B[K");
        }

        // Status bar (row 23, 1-indexed)
        anyos_std::print!("\x1B[{};1H", self.status_row() + 1);
        self.render_status_bar();

        // Command/message line (row 24, 1-indexed)
        anyos_std::print!("\x1B[{};1H", self.cmd_row() + 1);
        self.render_command_line();

        // Position cursor at edit position
        let screen_y = self.cy.saturating_sub(self.scroll_row) + 1; // 1-indexed
        let screen_x = GUTTER_WIDTH + self.cx + 1; // 1-indexed
        anyos_std::print!("\x1B[{};{}H", screen_y, screen_x);
    }

    fn render_status_bar(&self) {
        let fname = match &self.filename {
            Some(f) => f.as_str(),
            None => "[No Name]",
        };
        let modified_str = if self.modified { "[+]" } else { "" };
        let mode_str = match self.mode {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Command => "COMMAND",
            Mode::Search => "SEARCH",
            Mode::Replace => "REPLACE",
        };
        let pos = format!("Ln {}, Col {}", self.cy + 1, self.cx + 1);

        // Use bright white for status bar (no reverse video — terminal doesn't support bg colors)
        anyos_std::print!("\x1B[97m");

        let left = format!(" {} {} | {} ", fname, modified_str, mode_str);
        let right = format!(" {} ", pos);

        let pad = if self.screen_cols > left.len() + right.len() {
            self.screen_cols - left.len() - right.len()
        } else {
            0
        };

        anyos_std::print!("{}", left);
        for _ in 0..pad {
            anyos_std::print!("-");
        }
        anyos_std::print!("{}", right);
        anyos_std::print!("\x1B[0m\x1B[K");
    }

    fn render_command_line(&self) {
        match self.mode {
            Mode::Command => {
                anyos_std::print!(":{}", self.cmd_buf);
            }
            Mode::Search => {
                let ch = if self.search_forward { '/' } else { '?' };
                anyos_std::print!("{}{}", ch, self.cmd_buf);
            }
            _ => {
                if self.message_is_error {
                    anyos_std::print!("\x1B[31m{}\x1B[0m", self.message);
                } else {
                    anyos_std::print!("{}", self.message);
                }
            }
        }
        anyos_std::print!("\x1B[K");
    }
}
