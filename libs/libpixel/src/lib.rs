//! Arithmetic for drawing that the interface library, the compositor, the Dock,
//! the web view and small panels share, so that round edges, blended colours,
//! enlarged images and rounded coordinates look the same everywhere.
//! It only calculates: no windows, no files, no allocation. This also lets the
//! tests on the host use it.
#![no_std]

pub mod color;
pub mod coverage;
pub mod dpi;
pub mod marks;
pub mod panel;
pub mod pencil;
pub mod sampling;
pub mod shape;
