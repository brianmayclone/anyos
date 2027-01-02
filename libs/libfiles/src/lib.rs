//! What the Finder, the desktop and the file dialog know about files in
//! common: the list of drives with their names, and copying and moving.
//!
//! Nothing is drawn here and no question is asked; the caller does both. The
//! kernel decides about rights, checks in this library only explain a refusal
//! earlier.
#![no_std]
extern crate alloc;

pub mod transfers;
pub mod volumes;
pub mod versions;
