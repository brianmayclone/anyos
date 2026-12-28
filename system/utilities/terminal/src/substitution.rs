//! Errors of commands in `$(command)`. The words of a line are expanded before
//! its command runs, so they are shown first.
use anyos_std::{shell, Vec};

use libterminal::{TerminalBuffer, COLOR_FG};

static mut ERRORS: Vec<u8> = Vec::new();

/// Everything here runs in the only thread of the terminal.
fn errors() -> &'static mut Vec<u8> {
    unsafe { &mut *core::ptr::addr_of_mut!(ERRORS) }
}

pub fn init() {
    shell::on_substitution_errors(|bytes| errors().extend_from_slice(bytes));
}

/// On the screen, also if the output of the line goes to a file.
pub fn show_errors(buf: &mut TerminalBuffer) {
    let bytes = core::mem::take(errors());
    if bytes.is_empty() {
        return;
    }
    let captured = buf.capture.take();
    buf.current_fg = COLOR_FG;
    buf.write_str(&anyos_std::String::from_utf8_lossy(&bytes));
    buf.capture = captured;
}
