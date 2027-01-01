#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

/// The list of Debian packages, signed by Debian.
mod apt_release;
mod index;
#[cfg(any(not(feature = "host"), test))]
mod added_line;
#[cfg(any(not(feature = "host"), test))]
mod deb_tar;
#[cfg(any(not(feature = "host"), test))]
mod alternatives;
#[cfg(any(not(feature = "host"), test))]
mod system_users;
// Native chmod takes RMDC nibbles, not the octal bits in a Debian tar header.
// Share the encoding used by Linux chmod, including the execute-bit markers.
#[cfg(any(not(feature = "host"), test))]
use anyos_std::posix;
#[cfg(any(not(feature = "host"), test))]
mod caches;
#[cfg(any(not(feature = "host"), test))]
mod accounts;
#[cfg(any(not(feature = "host"), test))]
mod exit_status;
#[cfg(any(not(feature = "host"), test))]
mod tex;
#[cfg(any(not(feature = "host"), test))]
mod vendor;
#[cfg(any(not(feature = "host"), test))]
mod vendor_archive;
#[cfg(any(not(feature = "host"), test))]
mod toolchain;
#[cfg(any(not(feature = "host"), test))]
mod toolchain_archive;
#[cfg(any(not(feature = "host"), test))]
mod desktop_entry;
#[cfg(not(feature = "host"))]
mod desktop;
#[cfg(not(feature = "host"))]
pub use desktop::{addresses::running, application_name};
pub mod config;
pub mod installation;
pub mod local_file;
pub mod model;

#[cfg(not(feature = "host"))]
pub mod homes;
#[cfg(not(feature = "host"))]
pub mod system_folders;
#[cfg(not(feature = "host"))]
pub mod cli;
#[cfg(not(feature = "host"))]
pub mod daemon;
#[cfg(not(feature = "host"))]
pub mod manager;
#[cfg(not(feature = "host"))]
pub mod readiness;
#[cfg(not(feature = "host"))]
pub mod runtime;

#[cfg(not(feature = "host"))]
mod elf;
#[cfg_attr(feature = "host", allow(dead_code))]
mod case_names;
#[cfg_attr(feature = "host", allow(dead_code))]
mod subject;
#[cfg_attr(feature = "host", allow(dead_code))]
mod removal;
#[cfg(not(feature = "host"))]
mod package;
#[cfg(not(feature = "host"))]
mod apt_index;
#[cfg(not(feature = "host"))]
mod staging;
#[cfg_attr(feature = "host", allow(dead_code))]
mod deletion;
#[cfg(not(feature = "host"))]
mod rootfs;
#[cfg(all(test, feature = "host"))]
#[path = "rootfs/zone_file.rs"]
mod zone_file;

#[cfg(not(feature = "host"))]
pub use cli::run_cli;

#[cfg(feature = "host")]
pub mod hosttest;

/// Where local X11 displays have their sockets. All users of the system put
/// theirs there, so it has the permissions of /tmp.
#[cfg(not(feature = "host"))]
pub fn prepare_display_directory(rootfs: &str) {
    let path = alloc::format!("{}/tmp/.X11-unix", rootfs);
    if anyos_std::fs::mkdir(&path) == 0 {
        let _ = anyos_std::fs::chmod(&path, posix::encode(0o1777, true));
    }
}
