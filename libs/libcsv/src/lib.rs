//! CSV and TSV files, read and written.
//!
//! Nobody writes down in a CSV file how it is made, so [`decode`] finds the character set
//! and [`Dialect::detect`] the separator. Both can be set by hand for an import dialog.
//! Fields stay text: whether `1.234` is a number depends on the language and is not
//! decided here.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod charset;
mod dialect;
mod read;
mod write;

pub use charset::{decode, encode, Charset, Decoded, Encoded};
pub use dialect::Dialect;
pub use read::{Field, Reader};
pub use write::Writer;
