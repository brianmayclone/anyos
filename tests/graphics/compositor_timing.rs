// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/graphics/compositor_timing.rs
extern crate self as anyos_std;
pub use std::println;
#[path = "../../system/compositor/compositor/src/render/timing.rs"]
mod timing;
