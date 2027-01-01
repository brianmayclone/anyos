// SPDX-License-Identifier: MIT
//! Prints what an INF file sets for a PCI device, as lines for driver.conf:
//! `inf_values FILE VENDOR DEVICE SUBSYSTEM_VENDOR SUBSYSTEM REVISION` in hex.
use libinf::{Hardware, Inf};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let n: Vec<u32> = args[2..].iter().map(|a| u32::from_str_radix(a, 16).expect("hex number")).collect();
    let inf = Inf::parse(&std::fs::read(&args[1]).expect("file")).expect("no INF file");
    let card = Hardware {
        usb: false,
        vendor: n[0] as u16,
        device: n[1] as u16,
        subsystem: Some([n[2] as u16, n[3] as u16]),
        revision: n[4] as u16,
    };
    let found = inf.find(&card).expect("the file does not name this card");
    let setup = inf.setup(&found).expect("nothing to install");
    println!("service={}\nimage={}", setup.service, setup.image);
    // The layer hands out numbers and text only.
    for (name, value) in setup.values.iter().filter(|(_, v)| !v.starts_with("hex:")) {
        println!("value={name}:{value}");
    }
}
