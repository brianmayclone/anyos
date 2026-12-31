// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Packages of Office Open XML (DOCX, XLSX) and OpenDocument (ODT, ODS) files.
//!
//! [`Package`] reads one, [`Builder`] writes one, [`xml`] reads and writes the
//! parts. Files come from anywhere, so every size is checked against [`Limits`]
//! before anything is unpacked. Nothing is ever loaded from outside the file.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod build;
mod names;
mod package;
pub mod xml;

pub use build::Builder;
pub use package::{Package, Relationship};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a ZIP file. An Office file with a password is an old container, see `libole`.
    NotAPackage,
    /// The content needs a password.
    Encrypted,
    /// More than [`Limits`] allows, or than the format can hold.
    TooLarge,
    /// The package has no part of this name.
    Missing,
    /// The file breaks the rules of ZIP, XML or the package.
    Damaged,
}

/// The most that is taken from a file.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Unpacked bytes of one part
    pub part: usize,
    /// Unpacked bytes of all parts together
    pub total: u64,
    pub parts: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { part: 256 << 20, total: 1 << 30, parts: 20_000 }
    }
}
