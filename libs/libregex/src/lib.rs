//! The regular expressions of `libjs` without the rest of the JavaScript
//! engine, which is several megabytes. Both use the same sources.
#![no_std]
#![allow(dead_code, unexpected_cfgs)]
extern crate alloc;

#[path = "../../libjs/src"]
mod source {
    pub mod regexp;
    pub mod text;
    pub mod units;
}
pub use source::regexp;
use source::{text, units};

/// Texts keep their hash for the objects of JavaScript. Nothing here asks for it.
mod table {
    pub fn hash(key: &str) -> u32 {
        key.bytes().fold(0, |hash: u32, b| hash.wrapping_mul(31).wrapping_add(b.into()))
    }
}
