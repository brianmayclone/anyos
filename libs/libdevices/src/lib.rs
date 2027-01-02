//! Devices of this computer and the driver packages for them. Device Manager,
//! System Update and Settings use it.
//!
//! `model` sorts devices into classes, `names` names those without a driver,
//! `nvidia` names graphics cards, `products` other models and says why a
//! device has no driver, `shown` names a device that waits for one, `drivers` handles packages for anyOS,
//! `windows` those for Windows, `display` the graphics packages among them. `icons` has the picture of each class, for
//! programs with a window (feature `icons`). The library finds, checks and stores packages.
//! The kernel alone runs them. Windows, dialogs and downloads stay in the
//! programs.
#![no_std]
extern crate alloc;

pub mod about;
pub mod at_work;
pub mod cards;
pub mod date;
pub mod display;
pub mod drivers;
#[cfg(feature = "icons")]
pub mod icons;
pub mod model;
pub mod names;
pub mod nvidia;
pub mod products;
pub mod shown;
pub mod sight;
pub mod windows;
pub mod wireless;

fn t(en: &'static str, german: &'static str) -> &'static str {
    anyos_std::i18n::either(en, german)
}
