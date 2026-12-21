// SPDX-License-Identifier: MIT
use super::*;
use std::cell::Cell;

#[derive(Default)]
struct Ring {
    ticks: Cell<u64>,
    last: Vec<u32>,
    fence: u32,
    pixels: [u32; 2],
    stall: bool,
    skip_pixels: bool,
    busy: bool,
}

impl Queue for Ring {
    fn idle(&self) -> bool {
        !self.busy
    }
    fn completed(&self) -> u32 {
        self.fence
    }
    fn scratch_pixel(&self, x: u32) -> u32 {
        self.pixels[x as usize]
    }
    fn micros(&self) -> u64 {
        self.ticks.set(self.ticks.get() + 1000);
        self.ticks.get()
    }
    fn submit(&mut self, commands: &[u32]) -> bool {
        assert_eq!(commands.len() % 2, 0);
        self.last = commands.to_vec();
        let size = (commands[0] & 255) as usize + 2;
        let wide = match commands[size] {
            0x13004001 => false,
            0x13004002 => true,
            _ => panic!("missing post-sync write"),
        };
        assert_eq!(commands[size + 1], 0x1044);
        if self.stall {
            return true;
        }
        self.fence = commands[size + 2 + wide as usize];
        if commands[4] == 0x1000 && !self.skip_pixels {
            let dst = commands[2] as usize;
            self.pixels[dst] = match commands[0] {
                0x54300004 => commands[5],
                0x54300005 => commands[6],
                0x54f00006 => self.pixels[commands[5] as usize],
                0x54f00008 => self.pixels[commands[6] as usize],
                _ => panic!("unexpected blit"),
            };
        }
        true
    }
}
const BAR: u64 = 0x1_8000_0000;
fn panel() -> Surface {
    Surface::linear(BAR, 1 << 28, BAR + 0x200000, 7680, 1919, 1080).unwrap()
}

#[test]
fn generation_and_aperture_are_checked() {
    for id in [0x9a49, 0x7d55, 0xffff, 0x0000] {
        assert!(Engine::probe(Ring::default(), id, panel(), 0x1000).is_none());
    }
    for (addr, pitch, width, height) in [
        (BAR - 4096, 7680, 1919, 1080),
        (BAR + 1, 7680, 1919, 1080),
        (BAR + (1 << 28) - 4096, 7680, 1919, 1080),
        (BAR, 7680, 1921, 1080),
        (BAR, 32768, 1920, 1080),
        (BAR, 7680, 0, 1080),
        (BAR, 7680, 1920, u32::MAX),
    ] {
        assert!(Surface::linear(BAR, 1 << 28, addr, pitch, width, height).is_none());
    }
    for addr in [0, 1, 0x200000, 0x201000, 1 << 28] {
        assert!(Engine::probe(Ring::default(), 0x0166, panel(), addr).is_none());
    }
}

#[test]
fn gen7_and_gen9_fill_copy_and_completion_packets() {
    for id in [0x0166, 0x1916] {
        let mut b = Engine::probe(Ring::default(), id, panel(), 0x1000).unwrap();
        assert!(b.ready());
        assert!(b.fill(3, 5, 20, 10, 0x12345678));
        assert_eq!(
            b.queue.last,
            if id == 0x0166 {
                vec![
                    0x54300004, 0x03f01e00, 0x50003, 0xf0017, 0x200000, 0x12345678, 0x13004001,
                    0x1044, 4, 0,
                ]
            } else {
                vec![
                    0x54300005, 0x03f01e00, 0x50003, 0xf0017, 0x200000, 0, 0x12345678, 0x13004002,
                    0x1044, 0, 4, 0,
                ]
            }
        );
        assert!(b.copy(3, 5, 30, 20, 20, 10));
        assert_eq!(
            b.queue.last,
            if id == 0x0166 {
                vec![
                    0x54f00006, 0x03cc1e00, 0x14001e, 0x1e0032, 0x200000, 0x50003, 7680, 0x200000,
                    0x13004001, 0x1044, 5, 0,
                ]
            } else {
                vec![
                    0x54f00008, 0x03cc1e00, 0x14001e, 0x1e0032, 0x200000, 0, 0x50003, 7680,
                    0x200000, 0, 0x13004002, 0x1044, 0, 5,
                ]
            }
        );
        assert!(!b.copy(2, 2, 1, 1, 4, 4));
        assert!(!b.fill(u32::MAX, 0, 4, 4, 0));
        assert!(!b.fill(1918, 1079, 2, 1, 0));
        assert_eq!(b.queue.fence, 5);
        assert!(b.fill(1918, 1079, 1, 1, 0));
    }
}

#[test]
fn a_fence_alone_cannot_enable_acceleration() {
    for ring in [
        Ring {
            busy: true,
            ..Ring::default()
        },
        Ring {
            skip_pixels: true,
            ..Ring::default()
        },
        Ring {
            stall: true,
            fence: 1,
            ..Ring::default()
        },
    ] {
        assert!(Engine::probe(ring, 0x0166, panel(), 0x1000).is_none());
    }
    let mut b = Engine::probe(Ring::default(), 0x0166, panel(), 0x1000).unwrap();
    b.queue.stall = true;
    b.queue.fence = 4;
    assert!(!b.fill(0, 0, 4, 4, 0));
    assert!(!b.ready());
    b.queue.stall = false;
    assert!(!b.copy(1, 1, 6, 6, 2, 2));
    assert_eq!(b.queue.fence, 4);
}
