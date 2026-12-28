//! One shell with its text, in one pane.

use anyos_std::{String, Vec};
use libanyui_client as anyui;
use libterminal::*;

use crate::foreground::ForegroundProcess;
use crate::selection::Selection;
use crate::shell::{Shell, palette};
use crate::style::{FONT_ID_MONO, MAX_FONT_SIZE, MIN_FONT_SIZE};

/// Here-document state: collecting lines until delimiter is seen.
pub(crate) struct HereDocState {
    pub(crate) delimiter: String,
    pub(crate) command: String, // the command to feed the here-doc to (e.g. "cat")
    pub(crate) lines: Vec<String>,
}

pub(crate) struct Session {
    pub(crate) buf: TerminalBuffer,
    pub(crate) shell: Shell,
    pub(crate) fg_proc: Option<ForegroundProcess>,
    pub(crate) selection: Option<Selection>,
    pub(crate) su_pending_user: Option<String>,
    pub(crate) su_password: String,
    pub(crate) dirty: bool,
    pub(crate) scrollbar_dragging: bool,
    pub(crate) heredoc: Option<HereDocState>,
    pub(crate) font_size: u16,
    pub(crate) cell_w: u16,
    pub(crate) cell_h: u16,
    color_prompt: u32,
    color_fg: u32,
}

/// Compute cell dimensions from font size by measuring the actual font metrics.
pub(crate) fn cell_dims_for_font(font_size: u16) -> (u16, u16) {
    let (w, h) = anyui::measure_text("W", FONT_ID_MONO as u16, font_size);
    let cw = if w > 0 {
        w as u16
    } else {
        ((font_size as u32 * 8 + 6) / 13) as u16
    };
    let ch = if h > 0 {
        h as u16
    } else {
        ((font_size as u32 * 16 + 6) / 13) as u16
    };
    (cw.max(4), ch.max(8))
}

impl Session {
    pub(crate) fn new(
        cols: usize,
        rows: usize,
        aliases: Vec<(String, String)>,
        font_size: u16,
        color_prompt: u32,
        color_fg: u32,
    ) -> Self {
        let (cell_w, cell_h) = cell_dims_for_font(font_size);
        let mut shell = Shell::new();
        shell.aliases = aliases;
        Session {
            buf: TerminalBuffer::new(cols, rows, palette),
            shell,
            fg_proc: None,
            selection: None,
            su_pending_user: None,
            su_password: String::new(),
            dirty: false,
            scrollbar_dragging: false,
            heredoc: None,
            font_size,
            cell_w,
            cell_h,
            color_prompt,
            color_fg,
        }
    }

    pub(crate) fn set_font_size(&mut self, size: u16) {
        self.font_size = size.max(MIN_FONT_SIZE).min(MAX_FONT_SIZE);
        let (cw, ch) = cell_dims_for_font(self.font_size);
        self.cell_w = cw;
        self.cell_h = ch;
    }

    pub(crate) fn show_prompt(&mut self) {
        self.buf.current_fg = self.color_prompt;
        let prompt = self.shell.prompt();
        self.buf.write_str(&prompt);
        self.buf.current_fg = self.color_fg;
    }
}
