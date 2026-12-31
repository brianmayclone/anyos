// SPDX-License-Identifier: MIT
//! Guest parser probe with synthetic packets, independent of the PS/2 mouse.
#![no_std]
#![no_main]
#[path = "../../drivers/input/synaptics.rs"]
mod synaptics;
#[path = "../../drivers/input/touch.rs"]
mod touch;
anyos_std::entry!(main);

struct Port(usize);
impl synaptics::Port for Port {
    fn send(&mut self, _: u8) -> Option<()> {
        Some(())
    }
    fn reply(&mut self) -> Option<u8> {
        let v = [0x80, 0, 2].get(self.0).copied();
        self.0 += 1;
        v
    }
}
fn main() {
    let pad = synaptics::begin(&mut Port(0), (8, 1)).unwrap();
    let mut fingers = synaptics::Fingers::new(pad);
    let mut stream = synaptics::Stream::default();
    let mut n = 0;
    for (i, p) in [
        [0x90, 0xbb, 60, 0xc0, 184, 184],
        [0xb0, 0xbb, 60, 0xc4, 184, 184],
        [0x90, 0xbb, 60, 0xc0, 184, 184],
        [0x90, 0x7f, 60, 0xc0, 60, 208],
        [0x80, 0, 0, 0xc0, 0, 0],
        [0x90, 0xbb, 60, 0xc0, 184, 184],
        [0x80, 0, 0, 0xc0, 0, 0],
    ]
    .into_iter()
    .enumerate()
    {
        for byte in p {
            if let Some(packet) = stream.push(byte) {
                fingers.packet(packet, i as u32 * 12, (1920, 1080), |e| {
                    assert_eq!(e, (0, 0, 0, if n == 6 { 1 } else { 0 }));
                    n += 1;
                });
            }
        }
    }
    assert_eq!(n, 8);
    anyos_std::println!("PASS palm cancelled tap and motion, next tap delivered");
}
