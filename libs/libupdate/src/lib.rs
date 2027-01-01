//! Replacing the files of an installed anyOS: the list of a release
//! (`manifest`), the exchange of the files (`replacement`) and the notes that
//! let the next start finish an exchange (`journal`). The boot loader follows at
//! the next start (`loader`).
//!
//! `sysupdate` uses it for updates over the network, the installer for upgrades
//! from its medium and `init` after a power failure. Where a release comes from
//! and whether it is genuine is decided there, not here.
#![no_std]
extern crate alloc;

pub mod journal;
pub mod loader;
pub mod manifest;
pub mod replacement;
