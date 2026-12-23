//! Core data types for the dock.

use alloc::string::String;
use alloc::vec::Vec;

/// A decoded icon image ready for blitting.
#[derive(Clone)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

/// A single dock item (pinned app or transient running app).
pub struct DockItem {
    pub name: String,
    pub bin_path: String,
    /// Icon decoded at base `icon_size` resolution.
    pub icon: Option<Icon>,
    /// Icon decoded at `mag_size` resolution (for crisp magnified rendering).
    pub icon_hires: Option<Icon>,
    pub running: bool,
    /// TID of spawned process (0 = not running).
    pub tid: u32,
    /// Owners of the further instances when the program is grouped.
    pub others: Vec<u32>,
    /// true = from config file, false = transient (running only).
    pub pinned: bool,
}
