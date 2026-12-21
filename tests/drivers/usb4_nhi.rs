// SPDX-License-Identifier: MIT
#[path = "../../drivers/usb4/config.rs"]
mod usb4_config;
#[path = "../../drivers/usb4/dp.rs"]
mod usb4_dp;
#[path = "../../drivers/usb4/nhi.rs"]
mod usb4_nhi;
use usb4_config::Control;
use usb4_dp::Error;
use usb4_nhi::{Host, Rings};

#[repr(align(4096))]
struct Page([u32; 1024]);
struct Device {
    ticks: u64,
    generation: u64,
    retired: u32,
    memory: *mut u32,
    fault: u32,
}
impl Host for Device {
    fn generation(&self) -> u64 {
        self.generation
    }
    fn millis(&self) -> u64 {
        self.ticks
    }
    fn retire(&mut self) {
        self.retired += 1
    }
    fn sleep_ms(&mut self) {
        self.ticks += 1;
        if self.fault == 1 {
            return;
        }
        if self.fault == 2 {
            self.generation += 1;
            return;
        }
        let n = (self.ticks as usize - 1) % 4;
        let tx = 4 * n + 2;
        let rx = tx + 16;
        unsafe {
            let frame = *self.memory.add(tx);
            assert_eq!(*self.memory.add(rx), 4 << 20);
            let kind = if n % 2 == 0 { 1 } else { 2 };
            let size = if kind == 1 { 16 } else { 24 };
            assert_eq!(frame, 4 << 20 | kind * 0x11000 | size);
            assert_eq!(*self.memory.add(64 + n * 64), 0x11111111);
            *self.memory.add(tx) = 2 << 20;
            *self.memory.add(320 + n * 64) = 0x55555555;
            *self.memory.add(rx) = 2 << 20
                | match self.fault {
                    3 => 5 << 12 | 16,
                    4 => kind << 12 | 4095,
                    5 => kind << 12 | 1 << 20 | (40 - size),
                    _ => kind << 12 | (40 - size),
                };
        }
    }
}

fn simulate(fault: u32) {
    let mut bar = vec![0u32; 65536];
    bar[0x39640 / 4] = 32;
    let mut page = Page([0; 1024]);
    let memory = page.0.as_mut_ptr();
    let mut host = Device {
        memory,
        generation: 7,
        ticks: 0,
        retired: 0,
        fault,
    };
    let addr = bar.as_mut_ptr();
    let attach = |h| unsafe { Rings::attach(h, addr, memory.cast(), 0x1_0000_1000) };
    if fault == 6 {
        bar[0x29800 / 4] = 1 << 31;
        assert!(matches!(attach(&mut host), Err(Error::Busy)));
        assert_eq!(bar[0], 0);
        assert_eq!(host.retired, 0);
        return;
    }
    let mut r = attach(&mut host).unwrap();
    assert_eq!(bar[0], 4096);
    assert_eq!(bar[1], 1);
    assert_eq!(bar[0x8000 / 4], 4096 + 64);
    assert_eq!(bar[0x800c / 4], 256 << 16 | 4);
    let mut buf = [0; 24];
    for i in 0..10 {
        let kind = 1 + i % 2;
        let len = if kind == 1 { 16 } else { 24 };
        let got = r.exchange(
            if fault == 7 { 6 } else { 7 },
            kind,
            &[17; 24][..len],
            &mut buf,
        );
        if fault != 0 {
            assert_eq!(
                got,
                Err(match fault {
                    1 => Error::Io,
                    2 | 3 | 7 => Error::Changed,
                    _ => Error::Verify,
                })
            );
            assert_eq!(r.exchange(7, 1, &[0; 16], &mut buf), Err(Error::Cleanup));
            if fault == 7 {
                assert_eq!(bar[2], 0)
            }
            break;
        }
        assert_eq!(got, Ok((kind, 40 - len)));
        assert_eq!(buf[0], 85);
        let next = u32::from((i + 1) % 4);
        assert_eq!(bar[2], next << 16);
        assert_eq!(bar[0x8008 / 4], next);
    }
    drop(r);
    assert_eq!(host.retired, 1);
    assert!(host.ticks <= 100);
}
#[test]
fn wrap_both_rings() {
    simulate(0)
}
#[test]
fn timeout_unplug_event_bad_length_crc_and_stale_generation() {
    for i in [1, 2, 3, 4, 5, 7] {
        simulate(i)
    }
}
#[test]
fn preserve_firmware_ring() {
    simulate(6)
}
