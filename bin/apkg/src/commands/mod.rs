//! Command implementations for apkg.

pub mod autoremove;
pub mod clean;
pub mod info;
pub mod install;
pub mod list;
pub mod mirror;
pub mod remove;
pub mod search;
pub mod update;
pub mod upgrade;

/// Asks whether to go on. Enter means yes, Ctrl+D no.
fn confirmed() -> bool {
    use anyos_std::{fs, ipc, println};

    println!("Proceed? [Y/n] ");
    let mut buf = [0u8; 16];
    match fs::read(0, &mut buf) {
        0 => !ipc::has_terminal(),
        u32::MAX => true,
        n => {
            let answer = core::str::from_utf8(&buf[..n as usize]).unwrap_or("y").trim();
            !matches!(answer, "n" | "N" | "no")
        }
    }
}
