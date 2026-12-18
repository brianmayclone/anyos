//! Shared "About <App>" dialog.
//!
//! The compositor adds "About <App>" (item id `APP_MENU_ABOUT`) to every app
//! menu. `MenuBar::on_item` shows this dialog for it, so apps need no code of
//! their own. An app can add a description with `set_about_text()`; without
//! one the name, version and category come from the app's `Info.conf`.

use alloc::format;
use alloc::string::String;

use super::messagebox::{MessageBox, MessageBoxType};

/// Menu item id the compositor sends for "About <App>".
pub const APP_MENU_ABOUT: u32 = 0xFFF0;

static mut ABOUT_TEXT: Option<String> = None;

/// Replace the generic About text with the app's own text.
pub fn set_about_text(text: &str) {
    unsafe { *core::ptr::addr_of_mut!(ABOUT_TEXT) = Some(String::from(text)) };
}

/// Value of `key=` in an Info.conf.
fn conf_value(conf: &str, key: &str) -> Option<String> {
    conf.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| String::from(v.trim()))
    })
}

fn generic_text() -> String {
    let mut cwd = [0u8; 256];
    let n = anyos_std::fs::getcwd(&mut cwd);
    let conf = if n != u32::MAX && n > 0 {
        let dir = core::str::from_utf8(&cwd[..n as usize]).unwrap_or("");
        anyos_std::fs::read_to_string(&format!("{}/Info.conf", dir.trim_end_matches('/'))).ok()
    } else {
        None
    };
    let Some(conf) = conf else {
        return String::from("anyOS application");
    };
    let name = conf_value(&conf, "name").unwrap_or_else(|| String::from("anyOS application"));
    let mut text = name;
    if let Some(v) = conf_value(&conf, "version") {
        text.push_str(&format!("\nVersion {}", v));
    }
    if let Some(c) = conf_value(&conf, "category") {
        text.push_str(&format!("\nCategory: {}", c));
    }
    text.push_str("\n\nPart of anyOS.");
    text
}

/// Show the About dialog of this app.
pub fn show_about() {
    let custom = unsafe { (*core::ptr::addr_of!(ABOUT_TEXT)).clone() };
    let text = custom.unwrap_or_else(generic_text);
    MessageBox::show(MessageBoxType::Info, &text, Some("OK"));
}
