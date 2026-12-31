//! The Atheros start sequence and rings against a register model of the chip.
//! rustc --edition 2021 --test tests/drivers/atheros.rs && ./atheros
#![allow(dead_code)]
extern crate alloc;
#[path = "../../drivers/network/bus.rs"]
mod bus;
#[path = "../../drivers/network/atheros/chip.rs"]
mod chip;
#[path = "../../drivers/network/atheros/early.rs"]
mod early;
#[path = "../../drivers/network/atheros/kind.rs"]
mod kind;

/// The rings on ordinary memory instead of pages from the kernel.
#[path = "."]
mod network {
    pub mod dma {
        pub struct Ring<D, const N: usize>(Box<[u64; 512]>, Vec<Box<[u8; 4096]>>, std::marker::PhantomData<D>);
        impl<D, const N: usize> Ring<D, N> {
            pub fn allocate() -> Option<Self> {
                assert!(std::mem::size_of::<D>() * N <= 4096);
                Some(Self(Box::new([0; 512]), (0..N).map(|_| Box::new([0xaa; 4096])).collect(), Default::default()))
            }
            pub fn dma_base(&self) -> u64 {
                self.0.as_ptr() as u64
            }
            pub fn buffer_address(&self, i: usize) -> u64 {
                self.1[i].as_ptr() as u64
            }
            pub fn descriptor(&self, i: usize) -> *mut D {
                (self.0.as_ptr() as *mut D).wrapping_add(i)
            }
            pub unsafe fn receive(&self, i: usize, len: usize, out: &mut Vec<Vec<u8>>) {
                out.push(self.1[i][..len].to_vec());
            }
            pub unsafe fn transmit(&mut self, i: usize, data: &[u8]) {
                self.1[i][..data.len()].copy_from_slice(data);
            }
        }
    }
    #[path = "."]
    pub mod atheros {
        use crate::chip;
        #[path = "../../drivers/network/atheros/rings.rs"]
        mod rings;
        use rings::{Rings, COUNT};

        /// What the chip does with a frame from the cable
        unsafe fn arrive(r: &Rings, entry: usize, buffer: usize, buffers: u32, status: u32, fill: u8) {
            let b = r.bases();
            let address = *(b.rx as *const u64).add(buffer);
            std::slice::from_raw_parts_mut(address as *mut u8, 1536).fill(fill);
            let done = (b.done as *mut u32).add(entry * 4);
            *done = (buffer as u32) << 20 | buffers << 16 | 0x1234;
            *done.add(3) = 1 << 31 | status;
        }

        #[test]
        fn receives_across_the_end_of_the_list() {
            let mut r = Rings::allocate().unwrap();
            for turn in 0..300usize {
                let (i, mut out) = (turn % COUNT, Vec::new());
                assert_eq!(r.poll(&mut out), Ok(None));
                unsafe { arrive(&r, i, i, 1, 64, turn as u8) };
                // One buffer always stays with us, or full looks like empty.
                assert_eq!(r.poll(&mut out), Ok(Some(i as u16)));
                assert_eq!(out, [vec![turn as u8; 60]]);
            }
        }

        #[test]
        fn drops_what_is_damaged_and_keeps_going() {
            let mut r = Rings::allocate().unwrap();
            let mut out = Vec::new();
            unsafe {
                arrive(&r, 0, 0, 1, 64 | 1 << 20 | 1 << 21, 1); // checksum
                arrive(&r, 1, 1, 1, 10, 2); // too short
                arrive(&r, 2, 2, 3, 4000, 3); // three buffers
                arrive(&r, 3, 5, 1, 1518, 4);
            }
            assert_eq!(r.poll(&mut out), Ok(Some(5)));
            assert_eq!(out, [vec![4; 1514]]);
            unsafe { arrive(&r, 4, 6, 0, 64, 5) };
            assert_eq!(r.poll(&mut out), Err(()));
            r.rewind();
            assert_eq!(r.poll(&mut out), Ok(None));
            unsafe { arrive(&r, 0, 0, 1, 64, 6) };
            assert_eq!(r.poll(&mut out), Ok(Some(0)));
        }

        #[test]
        fn sends_until_the_queue_is_full() {
            let mut r = Rings::allocate().unwrap();
            let tx = r.bases().tx as *const [u32; 4];
            for i in 0..COUNT - 1 {
                let data = vec![i as u8; 14 + i];
                assert_eq!(r.transmit(&data, || panic!("asked too early")), Some(i as u16 + 1));
                let [length, flags, low, high] = unsafe { *tx.add(i) };
                assert_eq!((length, flags), (14 + i as u32, 1 << 31));
                let sent = (u64::from(high) << 32 | u64::from(low)) as *const u8;
                assert_eq!(unsafe { std::slice::from_raw_parts(sent, data.len()) }, data);
            }
            assert_eq!(r.transmit(&[1; 60], || 0), None);
            assert_eq!(r.transmit(&[1; 60], || 2), Some(0));
            assert_eq!(r.transmit(&[1; 60], || panic!("asked too early")), Some(1));
            assert_eq!(r.transmit(&[1; 60], || 2), None);
            assert_eq!(r.transmit(&[1; 1515], || 9), None);
            assert_eq!(r.transmit(&[], || 9), None);
        }
        #[test]
        fn both_receive_rings_share_a_page() {
            let chip::Bases { rx, done, count, .. } = Rings::allocate().unwrap().bases();
            assert!(rx + u64::from(count) * 8 <= done && done + u64::from(count) * 16 <= rx + 4096);
        }
    }
}

use bus::Bus;
use chip::{Bases, Chip, Link, EVENTS};
use early::Early;
use kind::Kind;
use std::collections::BTreeMap;

const BASES: Bases = Bases { rx: 0x1_2345_6000, done: 0x1_2345_6800, tx: 0x2_3456_7000, count: 128 };
const ADDRESS: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];

/// Registers of the chip, and those of the port behind them
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Space {
    Chip,
    Port,
    Debug,
    Extended,
}

struct Model {
    regs: Vec<u8>,
    behind: BTreeMap<(Space, u32), u32>,
    writes: Vec<(Space, u32, u32)>,
    reset_works: bool,
}

impl Model {
    fn new() -> Self {
        let mut m =
            Self { regs: vec![0; 0x2000], behind: BTreeMap::new(), writes: Vec::new(), reset_works: true };
        // As the firmware may leave it: running, link asleep.
        m.put(0x1488, 4, 0x2233_4455);
        m.put(0x148c, 4, 0x0211);
        m.put(0x12f8, 4, 0xffff_ffff);
        m.put(0x140c, 4, 0x0002_4cff);
        m.put(0x1480, 4, 3);
        m.put(0x15a0, 4, 1 << 31);
        m.put(0x1590, 4, 1 << 5);
        m.put(0x1524, 4, 0x0c00);
        m.behind.insert((Space::Debug, 0x3d), 0x00ff);
        m
    }
    fn get(&self, at: u32, size: usize) -> u32 {
        (0..size).fold(0, |v, i| v | u32::from(self.regs[at as usize + i]) << (8 * i))
    }
    fn put(&mut self, at: u32, size: usize, value: u32) {
        for i in 0..size {
            self.regs[at as usize + i] = (value >> (8 * i)) as u8;
        }
    }
    fn port(&mut self, value: u32) {
        assert_eq!(value & 3 << 22, 3 << 22);
        let (reg, data) = (value >> 16 & 0x1f, value & 0xffff);
        let (space, key) = if value & 1 << 30 != 0 {
            (Space::Extended, self.get(0x1448, 4))
        } else if reg == 0x1e {
            (Space::Debug, self.behind[&(Space::Port, 0x1d)])
        } else {
            (Space::Port, reg)
        };
        if value & 1 << 21 != 0 {
            let v = self.behind.get(&(space, key)).copied().unwrap_or(0);
            self.put(0x1414, 4, v);
        } else {
            self.behind.insert((space, key), data);
            if (space, key) != (Space::Port, 0x1d) {
                self.writes.push((space, key, data));
            }
            self.put(0x1414, 4, 0);
        }
    }
    fn write(&mut self, at: u32, size: usize, value: u32) {
        match at {
            0x1414 => return self.port(value),
            0x1448 => return self.put(at, size, value),
            _ => {}
        }
        self.writes.push((Space::Chip, at, value));
        let value = match at {
            0x1400 if value & 1 != 0 && self.reset_works => {
                // The rings and queues are gone, clock settings stay.
                self.put(0x15e0, 4, 0);
                self.put(0x1480, 4, 0);
                self.put(0x15a0, 4, 0);
                self.put(0x1590, 4, 0);
                value & !1
            }
            0x218 => value & !(1 << 11),
            0x204 => value & !1,
            // Writing ones clears; the top bit holds interrupts back.
            0x1600 => self.get(at, 4) & !value & !(1 << 31) | value & 1 << 31,
            _ => value,
        };
        self.put(at, size, value);
    }
    fn link(&mut self, up: bool, agreed: u32) {
        self.behind.insert((Space::Port, 1), if up { 4 } else { 0 });
        self.behind.insert((Space::Port, 0x11), agreed);
    }
    fn chip_writes(&self, at: u32) -> Vec<u32> {
        self.writes.iter().filter(|w| (w.0, w.1) == (Space::Chip, at)).map(|w| w.2).collect()
    }
}

impl Bus for Model {
    fn read8(&self, reg: u32) -> u8 {
        self.get(reg, 1) as u8
    }
    fn read16(&self, reg: u32) -> u16 {
        assert!(reg % 2 == 0);
        self.get(reg, 2) as u16
    }
    fn read32(&self, reg: u32) -> u32 {
        assert!(reg % 4 == 0);
        match reg {
            // Each part reports itself while it is switched on.
            0x1410 => {
                let macs = self.get(0x1480, 4) & 3;
                let queues = (self.get(0x15a0, 4) >> 31) << 2 | (self.get(0x1590, 4) >> 5 & 1) << 3;
                macs | queues
            }
            _ => self.get(reg, 4),
        }
    }
    fn write8(&mut self, reg: u32, value: u8) {
        self.write(reg, 1, value.into())
    }
    fn write16(&mut self, reg: u32, value: u16) {
        assert!(reg % 2 == 0);
        self.write(reg, 2, value.into())
    }
    fn write32(&mut self, reg: u32, value: u32) {
        assert!(reg % 4 == 0);
        self.write(reg, 4, value)
    }
    fn wait_us(&self, _: u64) {}
}

fn chips() -> impl Iterator<Item = Chip> {
    let revisions = [0x00, 0x01, 0x08, 0x09, 0x10, 0x18];
    revisions.into_iter().flat_map(|revision| {
        [false, true].map(|fast_only| Chip { revision, fast_only, patch: revision == 0, read_burst: 2 })
    })
}

#[test]
fn starts_and_waits_for_a_partner() {
    for chip in chips() {
        let mut m = Model::new();
        assert_eq!(chip.start(&mut m, &BASES), Ok(ADDRESS));
        assert_eq!((m.read32(chip::RX_RING), m.read32(chip::RX_HIGH)), (0x2345_6000, 1));
        assert_eq!((m.read32(chip::DONE_RING), m.read32(chip::RX_FREE)), (0x2345_6800, 127));
        assert_eq!((m.read32(chip::TX_RING), m.read32(chip::TX_HIGH)), (0x3456_7000, 2));
        assert_eq!((m.read32(chip::ADDRESS), m.read32(chip::ADDRESS + 4)), (0x2233_4455, 0x0211));
        assert_eq!((m.read32(chip::MASK), m.read32(chip::STATUS)), (EVENTS, 0));
        assert_eq!(m.read32(chip::MAC_CONFIG) & 3, 0, "nothing runs without a partner");
        assert_eq!(m.read32(0x12f8) & (1 << 12 | 1 << 3), 0, "link may sleep");
        assert_eq!(m.behind[&(Space::Port, 9)] != 0, !chip.fast_only);
        assert_eq!(m.behind[&(Space::Port, 0)], 0x9200);
    }
}

#[test]
fn follows_the_cable() {
    for chip in chips() {
        let mut m = Model::new();
        chip.start(&mut m, &BASES).unwrap();
        m.link(false, 0xac00);
        assert_eq!(chip.link(&mut m), None);
        m.link(true, 0x0400);
        assert_eq!(chip.link(&mut m), None, "speed not agreed yet");
        for (agreed, gigabit, full, speed) in
            [(0xac00, true, true, 2), (0x6c00, false, true, 1), (0x0c00, false, false, 1)]
        {
            m.link(true, agreed);
            let link = chip.link(&mut m);
            assert_eq!(link, Some(Link { gigabit, full }));
            chip.follow(&mut m, link).unwrap();
            let mac = m.read32(chip::MAC_CONFIG);
            assert_eq!((mac & 3, mac >> 20 & 3, mac >> 5 & 1 != 0), (3, speed, full));
            assert_ne!(m.read32(chip::RX_QUEUE) & chip::RX_QUEUE_ON, 0);
            assert_ne!(m.read32(chip::TX_QUEUE) & chip::TX_QUEUE_ON, 0);
        }
        chip.follow(&mut m, None).unwrap();
        assert_eq!(m.read32(0x1410), 0);
    }
}

#[test]
fn a_new_start_after_an_error_keeps_the_port() {
    let chip = Chip { revision: 0x10, fast_only: false, patch: false, read_burst: 2 };
    let mut m = Model::new();
    chip.start(&mut m, &BASES).unwrap();
    m.writes.clear();
    chip.set_up(&mut m, ADDRESS, &BASES).unwrap();
    assert!(m.writes.iter().all(|w| w.0 == Space::Chip));
    assert_eq!(m.read32(chip::MASK), EVENTS);
    // Buffers are only handed over after the reset, which forgets them.
    let reset = m.writes.iter().rposition(|w| w.1 == 0x1400 && w.2 & 1 != 0).unwrap();
    let handed = m.writes.iter().position(|w| (w.1, w.2) == (chip::RX_FREE, 127)).unwrap();
    assert!(reset < handed);
}

#[test]
fn events_are_acknowledged_once() {
    let mut m = Model::new();
    m.put(chip::STATUS, 4, 1 << 16);
    assert_eq!(Chip::events(&mut m), Some(false));
    assert_eq!(Chip::events(&mut m), None);
    m.put(chip::STATUS, 4, 1 << 10 | 1 << 12);
    assert_eq!(Chip::events(&mut m), Some(true));
    // Without interest, and a chip that is gone
    m.put(chip::STATUS, 4, 1 << 12);
    assert_eq!(Chip::events(&mut m), None);
    m.put(chip::STATUS, 4, u32::MAX);
    assert_eq!(Chip::events(&mut m), None);
}

#[test]
fn a_dead_chip_or_a_missing_address_is_an_error() {
    for chip in chips() {
        let mut m = Model::new();
        m.reset_works = false;
        assert!(chip.start(&mut m, &BASES).is_err());
        assert_eq!(m.chip_writes(chip::RX_RING), []);
        assert_eq!(m.read32(chip::MASK), 0);
        for bad in [0, 0x01ff] {
            let mut m = Model::new();
            m.put(0x1488, 4, 0);
            m.put(0x148c, 4, bad);
            assert!(chip.start(&mut m, &BASES).is_err());
        }
    }
}

fn early() -> impl Iterator<Item = Early> {
    early::IDS.into_iter().flat_map(|device| {
        [0xc0, 0xc1].map(|revision| Early { device, revision, read_burst: 2, write_burst: 1 })
    })
}

#[test]
fn the_early_generation_starts_and_follows_the_cable() {
    for chip in early() {
        let mut m = Model::new();
        // A memory with the address, which has to be read again
        m.put(0x1400, 4, 1 << 31);
        m.put(0x1108, 4, 1 << 29);
        let kind = Kind::Early(chip);
        assert_eq!(kind.start(&mut m, &BASES), Ok(ADDRESS));
        assert!(m.chip_writes(0x218).iter().any(|v| v & 1 << 11 != 0));
        assert_eq!(m.get(0x12f0, 4) & 2, 0, "clock of the memory stays on");
        assert_eq!(m.behind.get(&(Space::Debug, 0x3b)).map_or(0, |v| v & 8), 0);
        assert_eq!((m.read32(chip::RX_RING), m.read32(chip::RX_HIGH)), (0x2345_6000, 1));
        assert_eq!((m.read32(chip::DONE_RING), m.read32(chip::RX_FREE)), (0x2345_6800, 127));
        assert_eq!((m.read32(chip::TX_RING), m.read32(chip::TX_HIGH)), (0x3456_7000, 2));
        assert_eq!((m.read32(chip::MASK), m.read32(chip::STATUS)), (EVENTS, 0));
        assert_eq!(m.read32(0x1410), 0, "nothing runs without a partner");
        assert_eq!(m.read32(0x12f8) & (1 << 12 | 1 << 3), 0, "link may sleep");
        let fast = matches!(chip.device, 0x1062 | 0x2060 | 0x2062);
        assert_eq!(m.behind[&(Space::Port, 9)] == 0, fast);
        assert_eq!(m.behind[&(Space::Port, 0)], 0x9200);
        assert_eq!(m.behind[&(Space::Debug, 0x29)] & 0x8000, 0, "the port may sleep");

        for (agreed, gigabit, full, speed) in
            [(0xac00, true, true, 2), (0x6c00, false, true, 1), (0x0c00, false, false, 1)]
        {
            m.link(true, agreed);
            let link = kind.link(&mut m);
            if gigabit && fast {
                assert_eq!(link, None);
                continue;
            }
            assert_eq!(link, Some(Link { gigabit, full }));
            kind.follow(&mut m, link).unwrap();
            let mac = m.read32(chip::MAC_CONFIG);
            assert_eq!((mac & 3, mac >> 20 & 3, mac >> 5 & 1 != 0), (3, speed, full));
            assert_eq!(m.read32(0x1410), 0xf);
            assert_eq!(m.read32(chip::RX_QUEUE) & 7 << 4, 0, "one queue only");
        }
        kind.follow(&mut m, None).unwrap();
        assert_eq!(m.read32(0x1410), 0);

        // Frames sent are counted in the upper half.
        kind.send(&mut m, 77);
        assert_eq!((m.get(0x15f0, 2), m.get(0x15f2, 2)), (0, 77));
        m.put(0x15f4, 4, 45 << 16);
        assert_eq!(kind.sent(&m), 45);
        m.put(chip::STATUS, 4, 1 << 16 | 1 << 9);
        assert_eq!(Early::events(&mut m), Some(true));
        assert_eq!((m.read32(chip::STATUS), Early::events(&mut m)), (0, None));
        kind.stop(&mut m).unwrap();
        assert_eq!(m.read32(chip::MASK), 0);
    }
}

#[test]
fn the_early_generation_gives_up_cleanly() {
    for chip in early() {
        let mut m = Model::new();
        m.reset_works = false;
        assert!(chip.start(&mut m, &BASES).is_err());
        assert_eq!(m.chip_writes(chip::RX_RING), []);
        assert_eq!(m.read32(chip::MASK), 0);
        let mut m = Model::new();
        m.put(0x1488, 4, 0);
        m.put(0x148c, 4, 0);
        assert!(chip.start(&mut m, &BASES).is_err());
    }
}

#[test]
fn both_generations_send_through_one_face() {
    let mut m = Model::new();
    let kind = Kind::Later(chips().next().unwrap());
    kind.send(&mut m, 5);
    m.put(chip::TX_DONE, 2, 3);
    assert_eq!((m.get(chip::TX_NEXT, 2), kind.sent(&m)), (5, 3));
    assert_eq!(m.chip_writes(0x15f0), []);
}
