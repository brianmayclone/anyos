// SPDX-License-Identifier: MIT
//! Ordered records in one file: the storage of a registry hive.
//!
//! The file is a tree of pages. A change never writes over the state that is
//! valid on the disk: changed pages go to free places, and one of two head
//! pages then switches to them. After a power failure the last complete state
//! is there, so there is no log to replay.
//!
//! Only pages in use are in memory. This crate does no input or output of its
//! own: a call that needs a page which is not there returns `Error::Missing`,
//! without having changed anything. The caller loads the page without holding
//! its lock, hands it to `Store::supply` and calls again.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod bitmap;
mod cache;
mod checksum;
mod commit;
mod hive;
mod page;
mod store;
mod tree;

pub use cache::Memory;
pub use commit::Batch;
pub use hive::{Answer, Entry, Found, Hive, No, Values, PART};
pub use page::{Bytes, PAGE};
pub use store::{Store, HEADS, KEY_LIMIT, NUMBERS, VALUE_LIMIT};
pub use tree::{Change, Data};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// This page is on the disk, but not in memory.
    Missing(u32),
    /// The file is damaged.
    Damaged,
    /// Too many changes wait to be written, or there is no memory left.
    Full,
    /// The file has reached its largest size.
    Space,
    /// A name or value is too long.
    TooLong,
}
/// The commit that wrote this page, 0 if it is empty or damaged. Tells a file
/// whose first commit did not end from one that has lost its heads.
pub fn commit_of(bytes: &Bytes, number: u32) -> u64 {
    if page::check(bytes, number).is_ok() { page::generation(bytes) } else { 0 }
}
pub type Result<T> = core::result::Result<T, Error>;
