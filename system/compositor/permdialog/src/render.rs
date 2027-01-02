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
fn bundle_path(path: &str) -> &str {
    // Match a whole suffix so a parent such as Old.apps stays in the path.
    path.find(".app/").map_or(path, |end| &path[..end + 4])
}

pub fn icon_path(bundle: &str) -> String {
    let app = bundle_path(bundle);
    alloc::format!("{app}/Icon.ico")
}

/// The launch folder outside system locations, for example a download.
/// The name of an app says nothing about where it comes from.
pub fn foreign_folder(bundle: &str) -> Option<&str> {
    if bundle.starts_with("/Applications/") || bundle.starts_with("/System/") {
        return None;
    }
    let app = bundle_path(bundle);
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
    let relative = own.filter(|home| home.len() > 1).and_then(|home| folder.strip_prefix(home));
    let folder = shorten(folder, width, &measure);
    let text = match relative {
        Some("/Applications") => anyos_std::i18n::tf("Only for your account, in {}", &[&folder]),
        // Desktop launchers can point to installed programs or local copies.
        Some("/Desktop") => anyos_std::i18n::tf("Started from {}", &[&folder]),
        _ => anyos_std::i18n::tf("Not installed, started from {}", &[&folder]),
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
