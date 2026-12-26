//! Packages: one file with one application, signed by its publisher.
//!
//! ```text
//! "ANYPKG1\n"  length of the manifest (u32)  length of the content (u64)
//! manifest     see `manifest`
//! key (32)     signature (64) of everything above, Ed25519
//! content      the files one after another, in compressed blocks
//! ```
//! The numbers are little-endian. Nothing of a file is used before its
//! signature fits. Names and sizes come from the manifest alone.
#![cfg_attr(not(feature = "host"), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod build;
mod content;
#[cfg(feature = "system")]
pub mod install;
pub mod manifest;
pub mod publishers;

pub use content::unpack;
pub use manifest::{Item, Manifest};

use alloc::{vec, vec::Vec};
use libtls::crypto::ed25519;

pub type Result<T> = core::result::Result<T, &'static str>;
/// The file ends early, is no package or was changed.
pub const DAMAGED: &str = "The package is damaged or incomplete.";

const MAGIC: &[u8; 8] = b"ANYPKG1\n";
const START: usize = 20;
const SEAL: usize = 96;
const MANIFEST_MAX: usize = 16 << 20;

/// Bytes that are read where they are needed, such as an open file.
pub trait Source {
    fn len(&self) -> u64;
    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool;
}
impl Source for [u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> bool {
        let part = usize::try_from(at).ok().and_then(|at| self.get(at..)?.get(..buf.len()));
        part.map(|part| buf.copy_from_slice(part)).is_some()
    }
}

/// A package whose signature belongs to `key`. Whether the key may be trusted
/// is a question for `publishers`.
pub struct Package {
    pub manifest: Manifest,
    pub key: [u8; 32],
    /// Everything before the content. It stays with the installed application.
    pub head: Vec<u8>,
}

impl Package {
    pub fn open<S: Source + ?Sized>(source: &S) -> Result<Package> {
        let mut start = [0; START];
        if !source.read_at(0, &mut start) || start[..8] != *MAGIC {
            return Err("The file is not a package for this version of anyOS.");
        }
        let (manifest, content) = lengths(&start);
        let head = START as u64 + manifest as u64 + SEAL as u64;
        if manifest > MANIFEST_MAX || head.checked_add(content) != Some(source.len()) {
            return Err(DAMAGED);
        }
        let mut bytes = vec![0; head as usize];
        if !source.read_at(0, &mut bytes) {
            return Err(DAMAGED);
        }
        Self::from_head(bytes)
    }
    /// Reads what `head` kept of a package.
    pub fn from_head(head: Vec<u8>) -> Result<Package> {
        let signed = head.len().checked_sub(SEAL).filter(|n| *n >= START && head[..8] == *MAGIC).ok_or(DAMAGED)?;
        if lengths(&head).0 != signed - START {
            return Err(DAMAGED);
        }
        let key: [u8; 32] = head[signed..signed + 32].try_into().unwrap();
        if !ed25519::verify(&key, &head[..signed], &head[signed + 32..]) {
            return Err("The signature of the package does not fit. The file was changed or is damaged.");
        }
        let manifest = Manifest::parse(core::str::from_utf8(&head[START..signed]).map_err(|_| DAMAGED)?)?;
        Ok(Package { manifest, key, head })
    }
}
fn lengths(start: &[u8]) -> (usize, u64) {
    let manifest = u32::from_le_bytes(start[8..12].try_into().unwrap());
    (manifest as usize, u64::from_le_bytes(start[12..20].try_into().unwrap()))
}
