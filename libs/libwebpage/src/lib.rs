// SPDX-License-Identifier: MIT
//! Web pages for programs that do not draw them themselves: what a connection
//! asks for, done with libwebview. Sockets, shared memory and the clock belong
//! to the program that uses this, so all of it runs in tests on any computer
//! (`tests/browser/web_page.rs`).
//!
//! Still missing: loading remote documents and pictures, text fields, dialogs and other
//! scales than one pixel per point.
#![cfg_attr(not(feature = "host"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod connection;
mod exchange;
mod images;
mod page;
mod picture;

pub use connection::Connection;
pub use exchange::exchange;
pub use images::Decoder;
pub use libwebview::js::{ScriptRequest, ScriptResponse};

/// One HTTP hop. The launcher checks permission on every call.
pub type Broker = fn(&ScriptRequest) -> Option<ScriptResponse>;
pub use picture::{bytes, Canvas};

/// Draw a small page once, so that everything that is only loaded when it is
/// needed is there. For a service that gives up its access afterwards. False if
/// nothing was drawn.
pub fn prepare(decoder: Option<Decoder>) -> bool {
    struct Nowhere;
    impl Canvas for Nowhere {
        fn write(&mut self, _: usize, _: &[u32]) {}
    }
    let mut page = page::Page::new(&libwebwire::Open { width: 64, height: 64, scale: 1000, background: u32::MAX });
    page.load(include_str!("prepare.html"), "", false, None, decoder);
    let mut reports = alloc::vec::Vec::new();
    page.step(16, &mut reports);
    for report in core::mem::take(&mut reports) {
        if let libwebwire::Report::Memory(memory) = report {
            page.share(memory.memory, alloc::boxed::Box::new(Nowhere));
        }
    }
    page.step(16, &mut reports);
    reports.iter().any(|report| matches!(report, libwebwire::Report::Picture(_)))
}
