// SPDX-License-Identifier: MIT
//! Standalone host fixtures. No network, libhttp or broker access.
extern crate alloc;
extern crate self as libvcard;
extern crate self as anyos_std;
mod hashmap { pub use std::collections::HashMap; }
#[path="../../libs/stdlib/src/json.rs"] pub mod json;
#[path="../../libs/libvcard/src/model.rs"] pub mod model;
pub use model::{Contact,Labeled};
#[path="src/graph.rs"] mod graph;
