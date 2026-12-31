// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Files of Pages and Numbers since 2013.
//!
//! There is no public specification. What is known comes from free descriptions of
//! the format, so everything that is not understood is named as a loss. The files
//! are only read: a changed document is saved in another format.
//!
//! [`Store`] opens a file of either program and gives its objects by number,
//! [`proto::Message`] reads their fields, [`grid::Grid`] reads a table. [`read`]
//! makes a document of a Pages file.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod grid;
pub mod letters;
mod lists;
mod objects;
mod page;
pub mod proto;
mod snappy;
mod store;
mod styles;
mod table;
mod text;
pub mod value;

pub use store::{kind, App, Object, Store};
pub use styles::chain;
pub use text::read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A package, but not one of these programs, or not the one that was asked for
    NotADocument,
    /// Saved by iWork '09 or older
    TooOld,
    /// It has a password
    Encrypted,
    TooLarge,
    Damaged,
}

impl From<libopc::Error> for Error {
    fn from(error: libopc::Error) -> Self {
        match error {
            libopc::Error::NotAPackage => Error::NotADocument,
            libopc::Error::Encrypted => Error::Encrypted,
            libopc::Error::TooLarge => Error::TooLarge,
            libopc::Error::Missing | libopc::Error::Damaged => Error::Damaged,
        }
    }
}
