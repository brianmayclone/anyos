// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use anyos_std::println;
anyos_std::entry!(main);

fn main() {
    let mut created = false;
    let result = libvideo_gpu::probe(|card, profile, result| {
        println!(
            "VIDEO {:04x}:{:04x} Vulkan {}.{}.{} {:?} 1920x1088",
            card.vendor,
            card.device,
            (card.api >> 22) & 127,
            (card.api >> 12) & 1023,
            card.api & 4095,
            profile
        );
        match result {
            Ok(queue) => {
                created = true;
                println!(
                    "VIDEO session=created memory=ready images=ready queue={} decoded=0",
                    queue
                );
            }
            Err(reason) => println!("VIDEO skipped {}", reason),
        }
    });
    if let Err(reason) = result {
        println!("VIDEO unavailable {}", reason);
    }
    if !created {
        println!("VIDEO session=none");
    }
    println!("VIDEO inventory complete");
}
