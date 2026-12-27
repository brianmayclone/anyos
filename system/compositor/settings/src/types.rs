// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Data structures for the Settings app.

use alloc::string::String;

// ── Built-in page identifiers ───────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum BuiltinId {
    Dashboard,
    General,
    Profile,
    Power,
    Display,
    Rdp,
    Dock,
    Sound,
    Apps,
    FileTypes,
    Devices,
    Keyboard,
    Mouse,
    Bluetooth,
    Network,
    Certificates,
    Update,
}

// ── Page entry (shown in the sidebar) ───────────────────────────────────────

pub struct PageEntry {
    pub id: BuiltinId,
    pub name: String,
    pub icon: &'static str,
    pub group: &'static str,
    pub keywords: &'static str,
    /// Control ID of the panel View (0 = not yet built).
    pub panel_id: u32,
}
