//! The icon of the program that sent a notification or of the device it is about.
use alloc::{string::String, vec::Vec};
use anyos_std::{icons, sys};
use libanyui_client::{dpi, theme, Icon};

/// Name of the process a task belongs to. A notification may come from one of
/// its threads.
fn process_name(records: &[u8], mut tid: u32) -> Option<String> {
    let number = |row: &[u8], at: usize| u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
    for _ in 0..8 {
        let row = records.chunks_exact(sys::THREAD_RECORD).find(|row| number(row, 0) == tid)?;
        if row[7] & 1 != 0 {
            tid = number(row, 60);
            continue;
        }
        let name = &row[8..32];
        let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
        return core::str::from_utf8(&name[..end]).ok().filter(|name| !name.is_empty()).map(String::from);
    }
    None
}

/// Side of an icon in pixels of the display.
fn side() -> u32 {
    dpi::scale_size(crate::render::ICON, theme::get_scale_factor())
}

fn load(path: &str) -> Option<Vec<u32>> {
    Icon::load_scaled(path, side()).map(|icon| icon.pixels)
}

pub fn device(name: &str) -> Option<Vec<u32>> {
    load(&alloc::format!("/System/media/icons/devices/{name}.ico"))
}

/// The symbol of an app that a message of the system is about
pub fn app(bundle: &str) -> Option<Vec<u32>> {
    load(&icons::app_icon_path(bundle))
}

/// Icons that were already loaded, by process name.
#[derive(Default)]
pub struct Icons(Vec<(String, Vec<u32>)>);

impl Icons {
    /// A program without an icon of its own, or one that has already ended,
    /// gets the general icon of a program.
    pub fn of(&mut self, tid: u32) -> Option<Vec<u32>> {
        let name = sys::threads().and_then(|records| process_name(&records, tid)).unwrap_or_default();
        // Load them again after a change of the display scale.
        self.0.retain(|(_, pixels)| pixels.len() == (side() * side()) as usize);
        if let Some((_, pixels)) = self.0.iter().find(|(known, _)| *known == name) {
            return Some(pixels.clone());
        }
        let program = icons::find_app_bundle_by_process_name(&name).unwrap_or_else(|| alloc::format!("/System/bin/{name}"));
        let pixels = load(&icons::app_icon_path(&program)).or_else(|| load(icons::DEFAULT_APP_ICON))?;
        if self.0.len() == 16 {
            self.0.remove(0);
        }
        self.0.push((name, pixels.clone()));
        Some(pixels)
    }
}
