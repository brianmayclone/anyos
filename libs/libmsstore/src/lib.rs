//! Catalog and verified classic Windows downloads for anyOS Store.
//! The caller owns consent, search and installation workers, and user feedback.
//! A product without an installer is informational only.
#![no_std]
extern crate alloc;
#[cfg(feature = "host")]
extern crate std;

use alloc::{string::String, vec::Vec};

mod bundled;
mod catalog;
mod download;
mod microsoft;
mod store_http;

pub use bundled::bundled;
pub use catalog::{product, search};
pub use download::{download, valid_installer};

#[cfg(feature = "installation")]
mod install;
#[cfg(feature = "installation")]
pub use install::{
    install, installed, installed_actions, installed_entries, installed_products, remove,
};

/// Microsoft IDs start with XP or 9. Bundled WinGet IDs always contain a dot.
/// Use source and ID for identity, never the translated display name.
#[derive(Clone, Debug, Default)]
pub struct Product {
    pub id: String,
    pub source: String,
    pub name: String,
    pub publisher: String,
    pub description: String,
    pub license: String,
    pub version: String,
    pub website: String,
    pub category: String,
    pub screenshots: Vec<String>,
    /// Download size in bytes, or zero when not provided by the source.
    pub size: u64,
    pub installer: Option<Installer>,
}

#[derive(Clone, Debug, Default)]
pub struct Installer {
    pub url: String,
    pub sha256: String,
    pub kind: String,
    pub arch: String,
    pub scope: String,
    pub locale: String,
    /// Only known option sequences. Never interpret this as a command.
    pub silent: String,
    /// Optional uninstall record of this exact installer variant.
    pub registration: Option<Registration>,
}

/// Expected Windows registration. Compare all four fields as a unit.
/// The catalog publisher and package version can differ from these values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registration {
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// A single product key component, never a registry path.
    pub code: String,
}
