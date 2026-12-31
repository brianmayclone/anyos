// SPDX-License-Identifier: MIT
//! `live_start ORDER`: hand an order to the kernel and start that driver in the
//! running system. For test drivers without a signature, which `driverctl`
//! refuses.
#![no_std]
#![no_main]
use anyos_std::{fs, println, process, sys};

anyos_std::entry!(main);

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let path = process::args(&mut buf).trim();
    let Ok(order) = fs::read_to_string(path) else { process::exit(2) };
    // `bb:dd.f` in hexadecimal digits
    let part = |r: core::ops::Range<usize>| order.get(r).and_then(|t| u8::from_str_radix(t, 16).ok());
    let (Some(bus), Some(slot), Some(function)) = (part(0..2), part(3..5), part(6..7)) else { process::exit(2) };
    if fs::write_bytes("/System/Drivers/nt.display", order.as_bytes()).is_err() {
        process::exit(3);
    }
    let result = sys::start_windows_driver([bus, slot, function]);
    println!("live start: {}", result);
    println!("status: {:?}", sys::windows_driver_status([bus, slot, function]));
    process::exit((result != 0) as u32);
}
