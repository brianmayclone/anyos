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

/// The folder in one line of at most `width`. A long one loses its middle: the
/// beginning tells the drive and the user, the end the folder itself.
pub fn shorten(folder: &str, width: u32, measure: impl Fn(&str) -> u32) -> String {
    let all: alloc::vec::Vec<char> = folder.chars().collect();
    let mut keep = all.len();
    let mut line: String = folder.into();
    while keep > 2 && measure(&line) > width {
        keep -= 1;
        let end = keep / 2;
        line = all[..keep - end].iter().copied().chain(['…']).chain(all[all.len() - end..].iter().copied()).collect();
    }
    line
}

/// Where an app comes from, if not from the folder that only administrators change.
/// `own` is the home folder of the user, whose apps lie in Applications there.
/// One line, or two if both parts do not fit into `width`.
pub fn origin(bundle: &str, own: Option<&str>, width: u32, measure: impl Fn(&str) -> u32) -> Option<String> {
    let folder = foreign_folder(bundle)?;
    // Every program of the user may write there, so it is no proof of an installation.
    let mine = own.is_some_and(|home| home.len() > 1 && folder.strip_prefix(home) == Some("/Applications"));
    let folder = shorten(folder, width, &measure);
    let text = if mine {
        anyos_std::i18n::tf("Only for your account, in {}", &[&folder])
    } else {
        anyos_std::i18n::tf("Not installed, started from {}", &[&folder])
    };
    // Too long for one line: the folder gets its own and is not torn apart.
    Some(if measure(&text) > width {
        text.replacen(&alloc::format!(" {folder}"), &alloc::format!("\n{folder}"), 1)
    } else {
        text
    })
}

/// Release the singleton lock pipe and exit with the given code.
pub fn cleanup(lock_pipe: u32, code: u32) -> ! {
    if lock_pipe != 0 && lock_pipe != u32::MAX {
        ipc::pipe_close(lock_pipe);
    }
    process::exit(code);
}
