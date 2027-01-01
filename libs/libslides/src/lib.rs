// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Presentations without a window and without a file format.
//!
//! A [`Deck`] has slides, and masters with the layouts that slides are made from. What a
//! slide does not say comes from its layout, then from the master ([`Deck::whole`]).
//! Texts are blocks of `libdocument`, so the same code edits them as in anyPage.
//! [`draw`] turns a slide into commands of `libpdfwrite` for window, show, paper and PDF.
//!
//! Lengths are whole numbers of 1/914400 inch, y grows downwards.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod change;
pub mod desk;
pub mod draw;
pub mod ink;
pub mod lay;
pub mod layer;
pub mod model;
pub mod outline;
pub mod play;
pub mod shape;
pub mod text;
pub mod templates;
mod tips;
pub mod whole;

pub use desk::Desk;
pub use ink::{Base, Ink, Slot, Theme};
pub use model::*;
pub use shape::*;
pub use text::{Anchor, Fit, Level, Levels, Text, LEVELS};
pub use whole::Whole;

pub use libdocument::{length, About, Block, Kept, Length, Lists, Loss, Media};
