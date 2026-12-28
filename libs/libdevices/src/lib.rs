//! Devices of this computer and the driver packages for them. Device Manager,
//! System Update and Settings use it.
//!
//! `model` sorts devices into classes, `drivers` handles packages for anyOS,
//! `windows` those for Windows. `nvidia` names graphics cards. `icons` has the picture of each class, for
//! programs with a window (feature `icons`). The library finds, checks and stores packages.
//! The kernel alone runs them. Windows, dialogs and downloads stay in the
//! programs.
#![no_std]
extern crate alloc;

pub mod drivers;
#[cfg(feature = "icons")]
pub mod icons;
pub mod model;
pub mod nvidia;
pub mod windows;

fn t(en: &'static str, german: &'static str) -> &'static str {
    anyos_std::i18n::either(en, german)
}
