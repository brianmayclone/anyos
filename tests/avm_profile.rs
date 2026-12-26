// SPDX-License-Identifier: MIT
//! The saved settings of virtual machines, with the limits of the library.
//! rustc --edition 2021 --test tests/avm_profile.rs -o build/avm-profile
#![allow(dead_code)]
extern crate alloc;

#[path = "../libs/libavm/src/media.rs"]
mod media;
#[path = "../bin/avm/src/profile.rs"]
mod profile;
#[path = "../libs/libavm/src/systems.rs"]
mod systems;
