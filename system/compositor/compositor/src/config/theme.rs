//! System login palette and per-user desktop override.

use anyos_std::println;

use super::file::{read_string, register_manifest};

pub struct SavedTheme {
    pub mode: alloc::string::String,
    pub style: alloc::string::String,
}

pub fn read_theme() -> Option<SavedTheme> {
    register_manifest();
    let mode = read_string("theme/mode")?;
    let style = read_string("theme/style").unwrap_or_default();
    Some(SavedTheme { mode, style })
}

pub fn system_theme() -> u32 {
    u32::from(read_theme().is_some_and(|theme| theme.mode == "light"))
}

pub fn profile_theme() -> u32 {
    match libconf_schema::profile("compositor").read_string("theme_mode").as_deref() {
        Some("light") => 1,
        Some("dark") => 0,
        _ => system_theme(),
    }
}

pub fn save_theme(mode: u32) {
    // Style and accent are independent of the light/dark toggle.
    let value = if mode == 0 { "dark" } else { "light" };
    if let Err(err) = libconf_schema::profile("compositor").write_string("theme_mode", value) {
        println!("compositor: FAILED to save theme: {:?}", err);
    }
}
