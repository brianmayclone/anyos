//! Dialog layout constants, icon lookup and cleanup helper.

use alloc::string::String;
use anyos_std::ipc;
use anyos_std::process;

// ── Layout constants ──

pub const DIALOG_W: u32 = 400;
pub const PAD: i32 = 24;
pub const CARD_W: u32 = DIALOG_W - 2 * PAD as u32;
pub const ICON: u32 = 64;
/// Icon, title and note above the list.
pub const HEADER_H: u32 = 166;
pub const ROW_H: u32 = 50;
pub const FOOTER_H: u32 = 20 + BTN_H + PAD as u32;
pub const BTN_H: u32 = 34;
pub const GAP: u32 = 12;
pub const DEFAULT_ICON: &str = "/System/media/icons/program.ico";

/// The kernel passes the bundle or the program inside it.
pub fn icon_path(bundle: &str) -> String {
    let app = bundle.find(".app").map_or(bundle, |end| &bundle[..end + 4]);
    alloc::format!("{app}/Icon.ico")
}

/// The folder of an app that is not installed, for example a download.
/// The name of an app says nothing about where it comes from.
pub fn foreign_folder(bundle: &str) -> Option<&str> {
    if bundle.starts_with("/Applications/") || bundle.starts_with("/System/") {
        return None;
    }
    let app = bundle.find(".app").map_or(bundle, |end| &bundle[..end + 4]);
    match app.rfind('/')? {
        0 => Some("/"),
        end => Some(&app[..end]),
    }
}

/// Release the singleton lock pipe and exit with the given code.
pub fn cleanup(lock_pipe: u32, code: u32) -> ! {
    if lock_pipe != 0 && lock_pipe != u32::MAX {
        ipc::pipe_close(lock_pipe);
    }
    process::exit(code);
}
