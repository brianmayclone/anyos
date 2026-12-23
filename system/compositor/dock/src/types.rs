//! Core data types for the dock.

use alloc::string::String;
use alloc::vec::Vec;

use crate::starting::{Bounce, Start};

/// A decoded icon image ready for blitting.
#[derive(Clone)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

/// A single dock item (pinned app or transient running app).
#[derive(Default)]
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
    /// Set from the start of the program to its first window.
    pub start: Option<Start>,
    pub bounce: Option<Bounce>,
    /// Edge of the best image in the file of a Windows program, or 0. Windows
    /// often bring a smaller one.
    pub own_edge: u32,
}
