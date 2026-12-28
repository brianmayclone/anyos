// SPDX-License-Identifier: MIT
//! Use the same entry point and binary format as installed anyOS programs.
#![no_std]
#![no_main]
anyos_std::entry!(main);

#[link(name = "inventory", kind = "static")]
extern "C" {
    fn check_inventory();
}

fn main() {
    unsafe { check_inventory() }
}
