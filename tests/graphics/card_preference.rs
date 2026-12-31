//! Guest helper of two_renderers.py: shows or sets the graphics card that the
//! signed-in user prefers. `cardpref`, `cardpref BDF VENDOR DEVICE` in hex.
#![no_std]
#![no_main]
use anyos_std::println;
use libgpu::adapters::{pack, unpack};

anyos_std::entry!(main);

fn main() {
    let profile = libconf_schema::profile("settings");
    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let mut words = anyos_std::process::args(&mut buffer).split_whitespace().map(|w| u16::from_str_radix(w, 16));
    if let (Some(Ok(bdf)), Some(Ok(vendor)), Some(Ok(device))) = (words.next(), words.next(), words.next()) {
        let saved = profile.write_i64("graphics_card", pack(bdf, vendor, device) as i64).is_ok();
        println!("CARD saved={}", saved);
    }
    match unpack(profile.read_i64("graphics_card").unwrap_or(0) as u64) {
        Some((bdf, vendor, device)) => println!("CARD {:04x} {:04x}:{:04x}", bdf, vendor, device),
        None => println!("CARD automatic"),
    }
}
