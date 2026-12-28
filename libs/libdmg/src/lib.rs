//! Read-only access to macOS disk images, in user space.
//!
//! A [`Source`] supplies bytes. [`udif::Image`] unpacks a `.dmg`, [`open`]
//! finds the file system in it and returns its [`Volume`]. [`pkg::open`] does the
//! same for an installer package, [`archive::open`] for ZIP and TAR. Images are
//! untrusted: every offset is checked, tables and depths are bounded, and
//! there is no unsafe code.
#![cfg_attr(not(feature = "host"), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod apfs;
pub mod archive;
pub mod codec;
mod decmpfs;
pub mod folder;
pub mod hfs;
pub mod pkg;
pub mod plist;
pub mod read;
mod tree;
pub mod udif;
pub mod volume;
pub mod xar;
mod xml;

use alloc::boxed::Box;
pub use read::{Error, Result, Source};
pub use volume::{Kind, Node, Volume};

/// Finds the first HFS+ or APFS file system of a disk image.
pub fn open(file: Box<dyn Source>) -> Result<Volume> {
    let disk: Box<dyn Source> = match udif::Image::open(file)? {
        udif::Opened::Image(image) => Box::new(image),
        udif::Opened::Raw(file) => file,
    };
    let (start, len) = udif::find_volume(&*disk)?;
    let part = read::Part { source: disk, start, len };
    let mut magic = [0; 4];
    part.read_at(32, &mut magic)?;
    if &magic == b"NXSB" { apfs::open(Box::new(part)) } else { hfs::open(Box::new(part)) }
}
