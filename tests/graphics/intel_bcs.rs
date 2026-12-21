// SPDX-License-Identifier: MIT
//! Host-only legacy register model. No real GPU memory is touched.
use super::*;
use crate::{ACTIVE, BOOT_FB, CARD, SCREEN};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const DEV: PciDevice = PciDevice {
    bus: 0,
    device: 2,
    function: 0,
    vendor_id: 0x8086,
    device_id: 0x0166,
    bars: [0, 0, 0x8000000c, 1, 0, 0],
    ..CARD
};
static FB: FramebufferInfo = FramebufferInfo {
    gop_owner: Some((0, 2, 0)),
    addr: 0x1_8020_0000,
    ..SCREEN
};
struct Model {
    words: [u32; 1024],
    scratch: [u32; 17],
    registers: BTreeMap<u32, u32>,
    sync_timeout: bool,
    lost: bool,
    stalled: bool,
    writes: usize,
    flushes: usize,
    wraps: usize,
    held: bool,
}
impl Default for Model {
    fn default() -> Self {
        Self {
            words: [0; 1024],
            scratch: [0; 17],
            registers: BTreeMap::from([(MODE, IDLE), (HEAD, 0)]),
            sync_timeout: false,
            lost: false,
            stalled: false,
            writes: 0,
            flushes: 0,
            wraps: 0,
            held: false,
        }
    }
}
#[derive(Clone)]
struct Mock(Arc<Mutex<Model>>, u16, u32);
impl Default for Mock {
    fn default() -> Self {
        Self(Arc::default(), DEV.device_id, 4096)
    }
}
impl Lease for Mock {
    fn layout(&self) -> Layout {
        Layout {
            device_id: self.1,
            aperture: 0x1_8000_0000,
            bytes: 1 << 28,
            ring: self.2,
        }
    }
    fn owns(&self, scanout: u32, length: u32) -> bool {
        scanout == 0x200000 && length == FB.pitch * FB.height && !self.0.lock().unwrap().lost
    }
    fn read(&self, offset: u32) -> u32 {
        *self.0.lock().unwrap().registers.get(&offset).unwrap_or(&0)
    }
    fn write(&mut self, offset: u32, mut value: u32) -> bool {
        let mut m = self.0.lock().unwrap();
        m.writes += 1;
        if offset == INSTPM && !m.sync_timeout {
            value = 0;
        }
        if offset == TAIL && m.registers.get(&CTL) == Some(&1) && !m.stalled {
            let mut at = (m.registers[&HEAD] / 4) as usize;
            if value < m.registers[&HEAD] {
                m.wraps += 1;
            }
            while m.words[at] == 0 {
                at = (at + 1) % 1024;
            }
            let n = match m.words[at] {
                0x54300004 => 6,
                0x54f00006 => 8,
                _ => panic!("invalid command at {at}"),
            };
            assert_eq!(m.words[at + n], 0x13004001);
            assert_eq!(m.words[at + n + 1], self.2 + 8192 + 68);
            if m.words[at + 4] == self.2 + 8192 {
                let dest = m.words[at + 2] as usize;
                m.scratch[dest] = if n == 6 {
                    m.words[at + 5]
                } else {
                    m.scratch[m.words[at + 5] as usize]
                };
            }
            m.scratch[16] = m.words[at + n + 2];
            m.registers.insert(HEAD, value);
        }
        m.registers.insert(offset, value);
        true
    }
    fn ring_word(&mut self, index: usize, value: u32) {
        self.0.lock().unwrap().words[index] = value;
    }
    fn flush_writes(&mut self) {
        self.0.lock().unwrap().flushes += 1;
    }
    fn scratch_word(&self, index: usize) -> u32 {
        self.0.lock().unwrap().scratch[index]
    }
    fn micros(&self) -> u64 {
        0
    } // stalled clock exercises the iteration limit
    fn quarantine(&mut self) {
        self.0.lock().unwrap().held = true;
    }
}

#[test]
fn leased_gen6_and_gen7_rings_wrap_and_drain() {
    for (device_id, hws) in [(0x0126, 0x24080), (0x0166, 0x4280)] {
        let m = Mock(Arc::default(), device_id, 4096);
        BOOT_FB.set(Some(&FB));
        assert!(super::super::register_with_bcs(
            &PciDevice { device_id, ..DEV },
            m.clone()
        ));
        ACTIVE.with_borrow_mut(|g| {
            let d = g.as_mut().unwrap();
            assert!(d.has_accel());
            assert_eq!(m.read(hws), 8192);
            for _ in 0..160 {
                assert!(d.accel_fill_rect(1, 2, 100, 100, 0x11223344));
                assert!(d.accel_copy_rect(1, 2, 101, 2, 100, 100));
            }
            assert!(m.0.lock().unwrap().wraps >= 3);
            *g = None;
        });
        assert_eq!(
            m.read(CTL) | m.read(HEAD) | m.read(TAIL) | m.read(START) | m.read(hws),
            0
        );
        let state = m.0.lock().unwrap();
        assert_eq!(state.flushes, 323);
        assert!(!state.held);
    }
}

#[test]
fn no_writes_to_unowned_or_incompatible_hardware() {
    for (id, page, reg, value) in [
        (0x1916, 4096, CTL, 0),
        (0x0166, 0x1ff000, CTL, 0),
        (0x0166, 4096, START, 0x1234000),
        (0x0166, 4096, CTL, 1),
        (0x0166, 4096, MODE, IDLE | STOP),
    ] {
        let m = Mock(Arc::default(), id, page);
        m.0.lock().unwrap().registers.insert(reg, value);
        assert!(probe(
            &PciDevice {
                device_id: id,
                ..DEV
            },
            &FB,
            m.clone()
        )
        .is_none());
        assert_eq!(m.0.lock().unwrap().writes, 0);
    }
}

#[test]
fn stalled_or_reassigned_queue_cannot_be_reused() {
    let m = Mock::default();
    m.0.lock().unwrap().sync_timeout = true;
    assert!(probe(&DEV, &FB, m.clone()).is_none());
    assert!(m.0.lock().unwrap().held);
    for lost in [false, true] {
        let m = Mock::default();
        let mut b = probe(&DEV, &FB, m.clone()).unwrap();
        m.0.lock().unwrap().lost = lost;
        m.0.lock().unwrap().stalled = true;
        let before = m.0.lock().unwrap().writes;
        assert!(!b.fill(0, 0, 4, 4, 0));
        assert!(!b.ready());
        drop(b);
        let state = m.0.lock().unwrap();
        assert!(state.held);
        assert_eq!(state.writes, before + usize::from(!lost));
    }
}
