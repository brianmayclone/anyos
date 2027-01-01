// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use anyos_std::println;
anyos_std::entry!(main);

use libvideo_gpu::{packet::Packet, Profile};

// Check MP4 framing on the guest even if its only adapter runs on the CPU.
// These synthetic fragments exercise packaging, not picture decoding.
fn packet_test() -> bool {
    for profile in [Profile::AvcHigh, Profile::HevcMain, Profile::HevcMain10] {
        let (sample, expected, second): (&[u8], &[u8], u32) = match profile {
            Profile::AvcHigh => (
                &[0, 2, 0x65, 0x80, 0, 2, 0x65, 0x40],
                &[0, 0, 0, 1, 0x65, 0x80, 0, 0, 0, 1, 0x65, 0x40],
                6,
            ),
            _ => (
                &[0, 3, 0x26, 1, 0x80, 0, 3, 0x26, 1, 0x40],
                &[0, 0, 0, 1, 0x26, 1, 0x80, 0, 0, 0, 1, 0x26, 1, 0x40],
                7,
            ),
        };
        let Ok(packet) = Packet::from_mp4(profile, sample, 2, 96) else {
            return false;
        };
        if packet.bytes.len() != 96
            || packet.payload_len != expected.len()
            || !packet.bytes.starts_with(expected)
            || packet.offsets.as_slice() != [0, second]
            || packet.bytes[expected.len()..].iter().any(|b| *b != 0)
            || Packet::from_mp4(profile, &sample[..sample.len() - 1], 2, 96).is_ok()
        {
            return false;
        }
    }
    true
}

fn main() {
    if !packet_test() {
        println!("VIDEO packet test failed");
        anyos_std::process::exit(1);
    }
    println!("VIDEO packet test passed profiles=3 slices=2 aligned=96");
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
                    "VIDEO session=created memory=ready images=ready upload=ready queue={} decoded=0",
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
