// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! XML as a stream: one event after the other, never a whole tree.
//!
//! ```
//! use libopc::xml::{decode, Event, Reader};
//! const NAMES: &[(&str, &str)] = &[("w", "http://example.org/main")];
//! let bytes = br#"<x:p xmlns:x="http://example.org/main"><x:t x:n="1">Hi</x:t></x:p>"#;
//! let text = decode(bytes)?;
//! let mut reader = Reader::new(&text, NAMES);
//! while let Some(event) = reader.more()? {
//!     match event {
//!         // The own short name, whatever prefix the file uses
//!         Event::Start(tag) if tag.key() == ("w", "t") => {
//!             assert_eq!(tag.attr("w", "n"), Some("1"));
//!             assert_eq!(reader.text()?, "Hi");
//!         }
//!         _ => {}
//!     }
//! }
//! # Ok::<(), libopc::Error>(())
//! ```

mod read;
mod write;

pub use read::{decode, Attr, Event, Key, Reader, Tag};
pub use write::Writer;
