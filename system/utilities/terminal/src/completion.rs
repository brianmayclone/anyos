//! Completion of commands and paths with the tab key.

use libshellcommon;
use libterminal::*;

use crate::app;
use crate::shell::Shell;
use crate::style::{COLOR_PROMPT, COLOR_TITLE};

/// All builtins supported by the Terminal's embedded shell.
const TERMINAL_BUILTINS: &[&str] = &[
    "alias", "bg", "cd", "clear", "echo", "exit", "export", "false", "fg", "help", "jobs", "kill",
    "poweroff", "profile", "pwd", "reboot", "set", "sh", "shutdown", "source", "su", "theme",
    "opacity", "uname", "true", "unalias", "unset",
];

/// Erase the input portion of the current display line and rewrite it.
pub(crate) fn redraw_input_line(buf: &mut TerminalBuffer, shell: &Shell) {
    let prompt_len = shell.prompt().len();
    if buf.cursor_row < buf.lines.len() {
        buf.lines[buf.cursor_row].truncate(prompt_len);
    }
    buf.cursor_col = prompt_len;
    buf.current_fg = COLOR_FG;
    buf.write_str(&shell.line.text);
    buf.cursor_col = prompt_len + shell.line.cursor;
}

/// Handle Tab key for autocompletion — delegates to libshellcommon::complete().
pub(crate) fn handle_tab(shell: &mut Shell, buf: &mut TerminalBuffer) {
    let byte_pos = shell.cursor_byte_pos();
    let before_cursor = &shell.line.text[..byte_pos];

    match libshellcommon::complete(before_cursor, &shell.cwd, TERMINAL_BUILTINS) {
        libshellcommon::CompletionResult::None => {}
        libshellcommon::CompletionResult::Single(remaining, is_dir) => {
            for ch in remaining.chars() {
                shell.insert_char(ch);
            }
            if !is_dir {
                shell.insert_char(' ');
            }
            redraw_input_line(buf, shell);
        }
        libshellcommon::CompletionResult::Multiple(to_insert, completions) => {
            for ch in to_insert.chars() {
                shell.insert_char(ch);
            }
            buf.write_char('\n');
            let fg = app().active_profile.color_fg;
            for c in &completions {
                let is_dir = c.ends_with('/');
                let display = c.rsplit('/').nth(if is_dir { 1 } else { 0 }).unwrap_or(c);
                if is_dir {
                    buf.current_fg = COLOR_TITLE; // blue for directories
                    buf.write_str(display);
                    buf.write_str("/  ");
                } else {
                    buf.current_fg = fg;
                    buf.write_str(display);
                    buf.write_str("  ");
                }
            }
            buf.write_char('\n');
            buf.current_fg = COLOR_PROMPT;
            let prompt = shell.prompt();
            buf.write_str(&prompt);
            buf.current_fg = COLOR_FG;
            buf.write_str(&shell.line.text);
            let prompt_len = prompt.len();
            buf.cursor_col = prompt_len + shell.line.cursor;
        }
    }
}
