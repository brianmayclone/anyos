//! The index behind the search for files, see `docs/searchd-api.md`.
//!
//! `searchd` writes it, programs of the same user read it. It is one private
//! file of that user, so the rights of the file decide who can search. This
//! crate has no system calls: `Source` and `Sink` stand for the file.
#![no_std]
extern crate alloc;

pub mod build;
pub mod format;
pub mod kind;
pub mod office;
pub mod place;
pub mod query;
pub mod text;
