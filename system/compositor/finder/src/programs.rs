//! Single program files, which are no application bundles.
use anyos_std::{fs, i18n, process, String};
use libanyui_client as ui;

/// Whether a file holds machine code. Data must never be started: the loader
/// takes any bytes that are not an ELF image as a flat program.
pub fn is_program(path: &str) -> bool {
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return false;
    }
    let mut head = [0u8; 512];
    let read = fs::read(fd, &mut head);
    fs::close(fd);
    // read() reports an error as u32::MAX
    let head = head.get(..read as usize).unwrap_or(&[]);
    // The rule of the kernel for flat programs, see task/loader/flat.rs
    head.starts_with(b"\x7fELF") || (matches!(head, [0x50, 0x48 | 0x80.., ..]) && head.contains(&0))
}

/// Starts a program file. The user is asked first, unless it is part of anyOS
/// or of an installed application.
pub fn start(path: &str) {
    if installed(path) {
        launch(path);
        return;
    }
    let name = short(path.rsplit('/').next().unwrap_or(path));
    let path = String::from(path);
    ui::MessageBox::ask(
        &i18n::tf("Start the program “{}”?", &[&name]),
        i18n::t("Only start it if you trust where it comes from."),
        i18n::t("Start"),
        i18n::t("Cancel"),
        move |yes| {
            if yes {
                launch(&path);
            }
        },
    );
}

/// The way of the application bundles, with its questions for permissions.
fn launch(path: &str) {
    process::launch_app(path, &anyos_std::format!("\"{}\"", path));
}

/// Only an administrator can write to these folders.
fn installed(path: &str) -> bool {
    ["/System/", "/Applications/"].iter().any(|folder| path.starts_with(folder))
        && !path.split('/').any(|part| part == "..")
}

/// The question has one line. The end of the name stays visible.
fn short(name: &str) -> String {
    let count = name.chars().count();
    if count <= 26 {
        return name.into();
    }
    let start = name.chars().take(13);
    start.chain(['…']).chain(name.chars().skip(count - 12)).collect()
}
