//! Local Windows shortcuts for WXE and the Store. This codec works on bytes
//! and leaves path resolution, file access and launching to its callers.
#![no_std]

extern crate alloc;

mod codec;
pub use codec::{decode, encode, Link};
