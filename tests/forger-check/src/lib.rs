//! The part of Forger that turns the world into triangles, without the game
//! around it: that one is a program with a window and cannot run its tests.
//! Run them with `cargo test` in this folder.

#![allow(dead_code, unused_imports)]

extern crate alloc;
extern crate self as anyos_std;

pub use libforger::*;

/// The only thing the shapes ask the system for.
pub mod i18n {
    pub fn lang() -> &'static str {
        "de"
    }
}

#[path = "../../../apps/forger/src/mesh.rs"]
pub mod mesh;
#[path = "../../../apps/forger/src/render/surface.rs"]
pub mod surface;
#[path = "../../../apps/forger/src/textures.rs"]
pub mod textures;
