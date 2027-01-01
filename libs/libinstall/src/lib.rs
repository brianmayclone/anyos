//! Installs an archive of `apkg` completely or not at all. If the power fails in
//! between, `init` puts the replaced files back at the next start. Updates of
//! anyOS work differently, see `bin/sysupdate` and docs/system-updates.md.
#![no_std]

extern crate alloc;

pub mod catalog;
pub mod locks;
pub mod mirrors;
pub mod repository;
mod package;
mod transaction;
mod util;

pub use package::{install_package_archive, plain_name, PackageInstallResult};
pub use transaction::{has_pending_upgrade, recover_pending_upgrade};
