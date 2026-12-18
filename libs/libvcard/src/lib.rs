// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Contact model, vCard 3.0/4.0, CSV import/export, duplicate detection and
//! three-way merge. `no_std` + `alloc`, no other dependencies.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod csv;
pub mod escape;
pub mod merge;
pub mod model;
pub mod vcard;
pub mod xml;

pub use model::{Address, Contact, Kind, Labeled, SyncLink};
