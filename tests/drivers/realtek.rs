//! The Realtek start sequences against a register model of the chips.
//! rustc --edition 2021 --test tests/drivers/realtek.rs && ./realtek
#![allow(dead_code)]
extern crate alloc;
#[path = "../../drivers/network/bus.rs"]
mod bus;
#[path = "../../drivers/network/realtek/corrections.rs"]
mod corrections;
#[path = "../../drivers/network/realtek/gigabit.rs"]
mod gigabit;
#[path = "../../drivers/network/realtek/layout.rs"]
mod layout;
#[path = "../../drivers/network/realtek/multigig.rs"]
mod multigig;
#[path = "../../drivers/network/realtek/patch.rs"]
mod patch;
#[path = "../../drivers/network/realtek/registers.rs"]
mod registers;
#[path = "../../drivers/network/realtek/tables.rs"]
mod tables;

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
            pub fn buffer_ptr(&self, i: usize) -> *mut u8 {
                self.1[i].as_ptr() as *mut u8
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
    pub mod realtek {
        use crate::layout;
        #[path = "../../drivers/network/realtek/rings.rs"]
        mod rings;
        pub(crate) fn exercise(l: layout::Layout, whole: u32) {
            let mut r = rings::Rings::allocate(l).unwrap();
            let (rx, tx) = r.bases();
            let word = |base: u64, at: usize| (base + at as u64) as *mut u32;
            for turn in 0..300usize {
                let (i, data) = (turn % 128, [turn as u8; 40]);
                let last = if i == 127 { layout::LAST_ENTRY } else { 0 };
                unsafe {
                    let status = word(tx, i * l.tx_size);
                    if turn >= 128 {
                        // The chip has not sent the previous one yet.
                        assert!(!r.transmit(&data));
                        *status = last;
                    }
                    assert!(r.transmit(&data) && r.unsent());
                    assert_eq!(*status, layout::OWN | layout::TX_WHOLE | last | 60);
                    let address = *word(tx, i * l.tx_size + 8).cast::<u64>();
                    let sent = std::slice::from_raw_parts(address as *const u8, 60);
                    assert_eq!((&sent[..40], &sent[40..]), (&data[..], &[0; 20][..]));
                    // The chip sends it. If the entry is used again, it waits for the check above.
                    *status = last;
                    assert!(!r.unsent());
                    if turn + 128 < 300 {
                        *status = layout::OWN | last;
                    }

                    let status = word(rx, i * l.rx_size + l.rx_status);
                    let address = word(rx, i * l.rx_size + l.rx_address).cast::<u64>();
                    assert_eq!(*status, layout::OWN | last | 2048);
                    std::slice::from_raw_parts_mut(*address as *mut u8, 64).fill(turn as u8);
                    let buffer = *address;
                    *address = 0x1234; // some chips leave other data here
                    *status = whole | last | if turn == 7 { 10 } else { 64 };
                    let mut got = Vec::new();
                    r.poll(&mut got);
                    let want = if turn == 7 { vec![] } else { vec![vec![turn as u8; 60]] };
                    assert_eq!(got, want);
                    assert_eq!((*status, *address), (layout::OWN | last | 2048, buffer));
                }
            }
            assert!(!r.transmit(&[]) && !r.transmit(&[0; 1537]));

            // Started anew in the middle: all entries as at the beginning.
            unsafe {
                (0..128).for_each(|i| *word(tx, i * l.tx_size) &= !layout::OWN);
                assert_eq!(r.oldest(), None);
                let next = 300 % 128;
                assert!(r.transmit(&[1; 60]) && r.transmit(&[2; 60]));
                assert_eq!(r.oldest(), Some(next));
                *word(tx, next * l.tx_size) &= !layout::OWN;
                assert_eq!(r.oldest(), Some(next + 1));
                *word(rx, l.rx_status) = 0;
                r.clear();
                assert_eq!(r.oldest(), None);
                assert_eq!(*word(rx, l.rx_status), layout::OWN | 2048);
                assert!(r.transmit(&[3; 60]) && r.oldest() == Some(0));
                let mut got = Vec::new();
                r.poll(&mut got);
                assert!(got.is_empty());
            }
        }
    }
}

#[test]
fn rings_wrap_in_every_format() {
    network::realtek::exercise(layout::GIGABIT, 0x3000_0000);
    network::realtek::exercise(layout::multigig(false, false), 0x0300_0000);
    network::realtek::exercise(layout::multigig(true, false), 0x3000_0000);
    network::realtek::exercise(layout::multigig(true, true), 0x3000_0000);
}

use bus::{Bus, Result};
use registers::{MAC, RX_RING, TX_RING};
use std::collections::BTreeMap;

const RX: u64 = 0x1_2345_6000;
const TX: u64 = 0x2_3456_7000;
const ADDRESS: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];

/// Register space and the four spaces behind windows in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Space {
    Chip,
    MacCpu,
    Port,
    Lanes,
    Pci,
    Eri,
}

struct Model {
    regs: Vec<u8>,
    behind: BTreeMap<(Space, u32), u32>,
    writes: Vec<(Space, u32, u32)>,
    multigig: bool,
    reset_works: bool,
    /// The window to the network side never answers.
    eri_works: bool,
    /// Events that come up while others are cleared.
    arrives: u16,
}

impl Model {
    fn new(version: u32, multigig: bool) -> Self {
        let mut m = Self {
            regs: vec![0; 0x10000],
            behind: BTreeMap::new(),
            writes: Vec::new(),
            multigig,
            reset_works: true,
            eri_works: true,
            arrives: 0,
        };
        m.put(0x40, 4, version | 1 << 11);
        for (i, b) in ADDRESS.into_iter().enumerate() {
            m.regs[if multigig { 0x19e0 } else { 0 } + i] = b;
        }
        // Queues empty, out of the firmware's hands soon, link up.
        m.regs[0xd3] = 0x30 | 0x80;
        m.put(0xe2, 2, 0x0103);
        m.put(0xd2, 2, m.get(0xd2, 2) | 0x0200);
        m.put(0xf0, 4, 1 << 19);
        m.regs[0x6c] = 2;
        m.behind.insert((Space::Port, 0xa420), 3);
        m.behind.insert((Space::MacCpu, 0xeb58), 3);
        m.behind.insert((Space::MacCpu, 0xe614), 0xffff);
        m.behind.insert((Space::Pci, 0x70c), 0xffff_ffff);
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
    fn window(&mut self, space: Space, at: u32, key: u32, value: Option<u32>, busy_when_read: bool) {
        match value {
            Some(v) => {
                let v = match space {
                    // Reset of the port ends by itself.
                    Space::Port if key == 0xa400 => v & !0x8000,
                    Space::Port if key == 0xb820 => {
                        self.behind.insert((Space::Port, 0xb800), (v & 0x10) << 2);
                        v
                    }
                    _ => v,
                };
                self.behind.insert((space, key), v);
                self.writes.push((space, key, v));
                self.put(at, 4, 0);
            }
            None => {
                let v = self.behind.get(&(space, key)).copied().unwrap_or(0);
                self.put(at, 4, v | if busy_when_read { 1 << 31 } else { 0 });
            }
        }
    }
    fn write(&mut self, at: u32, size: usize, value: u32) {
        let data = (value >> 31 == 1).then_some(value & 0xffff);
        match (at, size, self.multigig) {
            (0xb0, 4, _) => return self.window(Space::MacCpu, at, (value >> 16 & 0x7fff) * 2, data, false),
            (0xb8, 4, _) => return self.window(Space::Port, at, (value >> 16 & 0x7fff) * 2, data, true),
            (0x80, 4, _) => return self.window(Space::Lanes, at, value >> 16 & 0x7f, data, true),
            (0x60, 4, false) => return self.window(Space::Port, at, value >> 16 & 0x1f, data, true),
            (0x68, 4, true) => {
                let key = value & 0xffc;
                if value >> 31 == 1 {
                    let v = self.get(0x64, 4);
                    self.behind.insert((Space::Pci, key), v);
                    self.writes.push((Space::Pci, key, v));
                    self.put(at, 4, 0);
                } else {
                    let v = self.behind.get(&(Space::Pci, key)).copied().unwrap_or(0);
                    self.put(0x64, 4, v);
                    self.put(at, 4, 1 << 31);
                }
                return;
            }
            (0x64, 4, true) => return self.put(at, 4, value),
            (0x74, 4, false) => {
                assert_eq!(value & 0xf000, 0xf000, "all four bytes");
                if !self.eri_works {
                    return self.put(at, 4, value & !(1 << 31));
                }
                let key = value & 0xfff;
                if value >> 31 == 1 {
                    let v = self.get(0x70, 4);
                    self.behind.insert((Space::Eri, key), v);
                    self.writes.push((Space::Eri, key, v));
                    self.put(at, 4, 0);
                } else {
                    let v = self.behind.get(&(Space::Eri, key)).copied().unwrap_or(0);
                    self.put(0x70, 4, v);
                    self.put(at, 4, 1 << 31);
                }
                return;
            }
            _ => {}
        }
        self.writes.push((Space::Chip, at, value));
        let value = match at {
            0x37 if self.reset_works => value & !0x10,
            // The version cannot be changed.
            0x40 => value & !0x7cf0_0000 | self.get(0x40, 4) & 0x7cf0_0800,
            0x3c if self.multigig => self.get(at, 4) & !value,
            0x3e => self.get(at, 2) & !value | u32::from(std::mem::take(&mut self.arrives)),
            _ => value,
        };
        self.put(at, size, value);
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
        self.get(reg, 4)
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

const MULTIGIG: [u32; 8] = [
    0x6090_0000, 0x6410_0000, 0x6810_0000, 0x6880_0000, 0x6890_0000, 0x6490_0000, 0x64a0_0000, 0x6c90_0000,
];

fn started(version: u32) -> (multigig::Chip, Model) {
    let mut m = Model::new(version, true);
    let chip = multigig::Chip::identify(m.read32(0x40)).unwrap();
    assert_eq!(chip.start(&mut m, RX, TX, 2048), Ok(ADDRESS));
    assert_eq!(m.read32(0x38), 0, "announces events before somebody listens");
    multigig::Chip::listen(&mut m);
    (chip, m)
}

#[test]
fn multigig_receives_sends_and_reports() {
    for version in MULTIGIG {
        let (chip, mut m) = started(version);
        assert_eq!(m.read8(0x37), 0x0c, "{chip:?}");
        // The mask is a register of its own, the status is cleared.
        assert_eq!(m.read32(0x38), 0x8023);
        assert_eq!(m.read32(0x3c), 0);
        assert_eq!((m.read32(RX_RING), m.read32(RX_RING + 4)), (RX as u32, (RX >> 32) as u32));
        assert_eq!((m.read32(TX_RING), m.read32(TX_RING + 4)), (TX as u32, (TX >> 32) as u32));
        assert_eq!(registers::read_mac(&m, MAC), ADDRESS);
        assert_eq!(m.read8(0xf2) & 0x08, 0, "gate still closed");
        assert_eq!(m.read8(0xd3) & 0x80, 0, "still in the firmware's hands");
        assert_eq!(m.read32(0x44) & 0x3f, 0x0e);
        assert_eq!(m.read8(0x50) & 0xc0, 0, "settings left open");
        // All speeds are offered and the port is asked to agree on one.
        let speeds = m.behind[&(Space::Port, 0xa5d4)];
        assert_eq!(speeds & 0x80, 0x80);
        assert_eq!(speeds & 0x0100 != 0, chip.short_tx());
        assert_eq!(m.behind[&(Space::Port, 0xa400)], 0x1200);
        multigig::Chip::send(&mut m);
        assert_eq!(m.chip_writes(0x90), [1]);
        assert_eq!(m.read32(0x38), 0x8023, "sending must not touch the interrupts");
    }
    assert!(multigig::Chip::identify(0x5400_0000).is_none());
    assert!(multigig::Chip::identify(u32::MAX).is_none());
}

#[test]
fn a_stopped_chip_starts_anew() {
    for version in MULTIGIG {
        let (chip, mut m) = started(version);
        m.regs[0x37] = 0;
        chip.stop(&mut m).unwrap();
        assert_eq!(m.read32(0x38), 0);
        assert_eq!(chip.start(&mut m, RX, TX, 2048), Ok(ADDRESS));
        assert_eq!((m.read8(0x37), m.read32(0x38)), (0x0c, 0), "{chip:?}");
        assert_eq!(m.read32(RX_RING), RX as u32);
    }
}

#[test]
fn entry_format_matches_what_the_chip_is_told() {
    for version in MULTIGIG {
        let (chip, m) = started(version);
        let l = layout::multigig(chip.short_rx(), chip.short_tx());
        assert_eq!(m.read32(0x44) & 1 << 24 != 0, l.rx_size == 32);
        assert_eq!(m.read8(0xd8) & 2 != 0, l.rx_size == 16);
        assert_eq!(m.behind[&(Space::MacCpu, 0xeb58)] & 1 != 0, l.tx_size == 32);
        assert!(l.rx_size * 128 <= 4096 && l.tx_size * 128 <= 4096);
    }
}

#[test]
fn only_whole_frames_without_errors_are_taken() {
    let old = layout::GIGABIT;
    let long = layout::multigig(false, false);
    let short = layout::multigig(true, true);
    for (l, whole, error) in [(old, 0x3000_0000, 1 << 21), (long, 0x0300_0000, 1 << 20), (short, 0x3000_0000, 1 << 22)] {
        assert_eq!(l.frame(whole | 64), Some(60));
        assert_eq!(l.frame(whole | layout::LAST_ENTRY | 1518), Some(1514));
        for bad in [whole | error | 64, whole | layout::OWN | 64, whole | 10, 64, whole & (whole - 1) | 64] {
            assert_eq!(l.frame(bad), None, "{bad:x}");
        }
    }
}

#[test]
fn gigabit_opens_the_gate_of_newer_chips() {
    for (version, gate, early) in [
        (0x5400_0000, true, 0x0800),
        (0x4c00_0000, true, 0x0800),
        (0x5080_0000, true, 0x0800),
        (0x2c80_0000, false, 0x3800),
        (0x2800_0000, false, 0),
        (0x3c00_0000, false, 0),
        (0x3000_0000, false, 0),
        (0x1000_0000, false, 0),
    ] {
        let mut m = Model::new(version, false);
        let chip = gigabit::Chip::identify(m.read32(0x40));
        assert_eq!(chip.start(&mut m, RX, TX, 2048), Ok((ADDRESS, Default::default())));
        assert_eq!(m.read16(0x3c), 0, "announces events before somebody listens");
        gigabit::Chip::listen(&mut m);
        assert_eq!(m.read32(0xf0) & 1 << 19 == 0, gate, "{version:x}");
        assert_eq!(m.read32(0x44), 0xe70e | early);
        assert_eq!((m.read8(0x37), m.read16(0x3c), m.read16(0x3e)), (0x0c, 0x8023, 0));
        assert_eq!((m.read32(RX_RING), m.read32(TX_RING + 4)), (RX as u32, 2));
        // The port was off: it has to look for a partner again.
        assert_eq!(m.behind[&(Space::Port, 0)], 0x1200);
        gigabit::Chip::send(&mut m);
        assert_eq!(m.chip_writes(0x38), [0x40]);
    }
}

#[test]
fn gigabit_is_taken_from_the_firmware() {
    for (version, h, managed) in [(0x5410_0000, true, false), (0x4c00_0000, false, false), (0x5010_0000, false, true)] {
        let mut m = Model::new(version, false);
        // Left behind: energy saving on the line and a filter that is set.
        m.behind.insert((Space::Eri, 0x1b0), 0xabcd_1003);
        m.behind.insert((Space::Eri, 0xdc), 0x0001_0001);
        m.regs[0x37] = 0x0c;
        gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
        let at = |space, reg, value: u32| m.writes.iter().position(|w| (w.0, w.1) == (space, reg) && w.2 == value);
        // Nothing may arrive any more before the chip changes hands, and that
        // comes before the reset and the rings.
        let closed = m.writes.iter().position(|w| w.1 == 0xf0 && w.2 & 1 << 19 != 0).unwrap();
        let taken = m.writes.iter().position(|w| (w.0, w.1) == (Space::Chip, 0xd3) && w.2 & 0x80 == 0).unwrap();
        let reset = at(Space::Chip, 0x37, 0x10).unwrap();
        let buffers = at(Space::Eri, 0xc8, 0x0008_0002).unwrap();
        let on = at(Space::Chip, 0x37, 0x0c).unwrap();
        assert!(closed < taken && taken < reset && reset < buffers && buffers < on, "{version:x}");
        assert_eq!(m.read8(0xd3) & 0x80, 0);
        assert_eq!(m.read32(0xf0) & 1 << 19, 0);
        assert_eq!(m.behind[&(Space::MacCpu, 0xe8de)] & 0xc000, 0x8000);
        assert_eq!(m.behind[&(Space::Eri, 0xe8)], 0x0010_0006);
        assert_eq!((m.behind[&(Space::Eri, 0xcc)], m.behind[&(Space::Eri, 0xd0)]), if managed { (0x2f, 0x5f) } else { (0x38, 0x48) });
        assert_eq!(m.behind[&(Space::Eri, 0x1b0)], 0xabcd_0000);
        assert_eq!(m.behind[&(Space::Eri, 0xdc)], if h { 0x0001_001d } else { 0x0001_0001 });
        assert!(at(Space::Eri, 0xdc, 0x0001_0000).is_some(), "the filter was not started anew");
        assert_eq!(m.behind.get(&(Space::MacCpu, 0xe0d6)).copied(), h.then_some(0x017f));
        assert_eq!(m.read32(0x40) & 0x80, 0x80);
        assert_eq!(m.read8(0x50) & 0xc0, 0, "settings left open");
    }
    // Older chips do not know these windows.
    let mut m = Model::new(0x2c80_0000, false);
    gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
    assert!(!m.writes.iter().any(|w| matches!(w.0, Space::Eri | Space::MacCpu)));
}

#[test]
fn a_slow_chip_starts_and_tells() {
    let start = |m: &mut Model| gigabit::Chip::identify(m.read32(0x40)).start(m, RX, TX, 2048).unwrap().1;
    let mut m = Model::new(0x5410_0000, false);
    m.regs[0xd3] = 0;
    assert_eq!(start(&mut m), gigabit::Late { lists: 2, settings: 0 });
    assert_eq!(m.read8(0x37), 0x0c);
    let mut m = Model::new(0x5410_0000, false);
    m.eri_works = false;
    let late = start(&mut m);
    assert!(late.lists == 0 && late.settings > 5, "{late:?}");
    assert_eq!(m.read8(0x37), 0x0c);
}

#[test]
fn a_working_link_is_left_alone() {
    let mut m = Model::new(0x5400_0000, false);
    m.behind.insert((Space::Port, 0), 0x1140);
    gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
    assert!(!m.writes.iter().any(|w| (w.0, w.1) == (Space::Port, 0)));
}

#[test]
fn newer_gigabit_chips_save_no_power_while_they_work() {
    for (version, h, managed) in [(0x5410_0000, true, false), (0x4c00_0000, false, false), (0x5010_0000, false, true)] {
        let mut m = Model::new(version, false);
        // A link that works, and all kinds of saving left on
        m.behind.insert((Space::Port, 0), 0x1140);
        for (reg, value) in [(0xa430, 0x9007), (0xa432, 0x0811), (0xa442, 0x0888), (0xa5d0, 0x0006), (0xc426, 0x4000 | 8000)] {
            m.behind.insert((Space::Port, reg), value);
        }
        m.behind.insert((Space::MacCpu, 0xe092), 0x1204);
        m.behind.insert((Space::MacCpu, 0xd412), 0x7123);
        (m.regs[0xd0], m.regs[0xf2], m.regs[0x54]) = (0xc1, 0x41, 0x23);
        gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
        let port = |reg| m.behind[&(Space::Port, reg)];
        assert_eq!((port(0xa432), port(0xa5d0)), (0x0801, 0));
        assert_eq!((port(0xa430), port(0xa442)), if h { (0x9002, 0x0808) } else { (0x9003, 0x0888) }, "{version:x}");
        // The partner learns about it.
        assert_eq!(port(0), 0x1200);
        let mac = |reg| m.behind[&(Space::MacCpu, reg)];
        assert_eq!((mac(0xe092), mac(0xd412)), if h { (0x1200, 0x7000 | 2000) } else { (0x1204, 0x7123) });
        assert_eq!((m.regs[0xd0], m.regs[0xf2]), if h || managed { (1, 1) } else { (0xc1, 0x41) });
        assert_eq!(m.regs[0x54], 0x20);
        assert_eq!(m.behind.get(&(Space::Lanes, 5)).copied(), h.then_some(0x2089));
        // The next start finds nothing to change, so the link stays.
        m.behind.insert((Space::Port, 0), 0x1140);
        m.writes.clear();
        gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
        assert!(!m.writes.iter().any(|w| (w.0, w.1) == (Space::Port, 0)));
    }
    let mut m = Model::new(0x2c80_0000, false);
    m.behind.insert((Space::Port, 0xa5d0), 6);
    gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
    assert_eq!(m.behind[&(Space::Port, 0xa5d0)], 6, "older chips have no such window");
}

#[test]
fn newer_gigabit_chips_do_not_sleep_on_the_link() {
    for version in [0x4c00_0000, 0x5000_0000, 0x5400_0000, 0x5c80_0000] {
        let mut m = Model::new(version, false);
        (m.regs[0x53], m.regs[0x56]) = (0x90, 0x03);
        gigabit::Chip::identify(m.read32(0x40)).start(&mut m, RX, TX, 2048).unwrap();
        // Only these two bits, whatever else the chip has there
        assert_eq!((m.read8(0x53) & 0xd0, m.read8(0x56)), (0x10, 0x02), "{version:x}");
        assert_eq!(m.read8(0x50) & 0xc0, 0, "settings left open");
    }
}

#[test]
fn events_are_acknowledged_once() {
    let mut m = Model::new(0x5400_0000, false);
    m.put(0x3e, 2, 0x21);
    assert_eq!(gigabit::Chip::events(&mut m), Some(true));
    assert_eq!(gigabit::Chip::events(&mut m), None);
    let mut m = Model::new(0x6410_0000, true);
    m.put(0x3c, 4, 0x20);
    assert_eq!(multigig::Chip::events(&mut m), Some(false));
    assert_eq!(multigig::Chip::events(&mut m), None);
    // A removed device answers with ones.
    m.put(0x3c, 4, u32::MAX);
    assert_eq!(multigig::Chip::events(&mut m), None);
}

#[test]
fn an_event_during_the_acknowledgement_is_announced_again() {
    // With MSI the chip sends a message when the first event comes up. One that
    // arrives between reading and clearing must not wait for others.
    let mut m = Model::new(0x5400_0000, false);
    m.put(0x3c, 2, 0x8023);
    m.put(0x3e, 2, 0x01);
    m.arrives = 0x20;
    assert_eq!(gigabit::Chip::events(&mut m), Some(true));
    assert_eq!(m.read16(0x3e), 0x20);
    let mask = m.chip_writes(0x3c);
    assert_eq!(mask, [0, 0x8023]);
    let last = |at| m.writes.iter().rposition(|w| (w.0, w.1) == (Space::Chip, at)).unwrap();
    assert!(last(0x3e) < last(0x3c));
}

#[test]
fn only_chips_that_can_send_messages_do() {
    for (version, messages) in [
        (0x5400_0000, true), (0x4c00_0000, true), (0x5080_0000, true), (0x5c80_0000, true), (0x2c80_0000, true),
        (0x4800_0000, true), (0x2800_0000, true), (0x2880_0000, true), (0x3c00_0000, true), (0x4080_0000, true),
        (0x4480_0000, true),
        // 8102E, 8401, the first 8168B and 8169
        (0x3480_0000, false), (0x2480_0000, false), (0x2400_0000, false), (0x3000_0000, false),
        (0x3800_0000, false), (0x1000_0000, false), (0, false),
    ] {
        assert_eq!(gigabit::Chip::identify(version).messages, messages, "{version:x}");
    }
}

#[test]
fn a_dead_chip_or_a_missing_address_is_an_error() {
    let fails = |m: &mut Model, multi: bool| -> Result<[u8; 6]> {
        if multi {
            multigig::Chip::identify(0x6410_0000).unwrap().start(m, RX, TX, 2048)
        } else {
            gigabit::Chip::identify(0x5400_0000).start(m, RX, TX, 2048).map(|(mac, _)| mac)
        }
    };
    for multi in [false, true] {
        let mut m = Model::new(if multi { 0x6410_0000 } else { 0x5400_0000 }, multi);
        m.reset_works = false;
        assert!(fails(&mut m, multi).is_err());
        assert_eq!(m.chip_writes(RX_RING), []);
        let mut m = Model::new(0, multi);
        m.regs[if multi { 0x19e0 } else { 0 }..][..6].fill(0xff);
        assert!(fails(&mut m, multi).is_err());
    }
}

fn patch_of(steps: &[u32]) -> patch::Patch {
    patch::Patch::read(&steps.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()).unwrap()
}
#[test]
fn corrections_reach_the_registers_of_port_and_mac() {
    // Page 0xa43, register 0x13; common register 0x14; page 0xfc0 of the MAC
    let steps = [0x801f_0a43, 0x8013_1234, 0x801f_0000, 0x8014_0005, 0x4000_0001, 0x801f_0fc0, 0x8026_0007, 0x4000_0000, 0x801f_0000];
    let mut m = Model::new(0x5410_0000, false);
    assert!(corrections::apply(&mut m, &patch_of(&steps)).is_ok());
    assert_eq!(m.writes, [(Space::Port, 0xa436, 0x1234), (Space::Port, 0xa428, 5), (Space::MacCpu, 0xfc26, 7)]);
    // A register below 16 on another page does not exist.
    let mut m = Model::new(0x5410_0000, false);
    assert!(corrections::apply(&mut m, &patch_of(&[0x801f_0a43, 0x8001_0001])).is_err());
    assert_eq!(m.writes, [(Space::Port, 0xa400, 0x1200)], "the port is reset");
}
#[test]
fn every_newer_chip_has_its_file_and_starts_after_it() {
    for version in MULTIGIG {
        assert!(corrections::file(version, false).is_some(), "{version:x}");
        let (chip, mut m) = started(version);
        chip.stop(&mut m).unwrap();
        corrections::apply(&mut m, &patch_of(&[0x801f_0a43, 0x8013_1234])).unwrap();
        chip.start(&mut m, 0x1000, 0x2000, 1536).unwrap();
    }
    for (version, slow, name) in [
        (0x5410_0000, false, "rtl8168h-2.fw"), (0x5410_0000, true, "rtl8107e-2.fw"), (0x4c00_0000, false, "rtl8168g-2.fw"),
        (0x5090_0000, false, "rtl8168g-3.fw"), (0x5090_0000, true, "rtl8106e-2.fw"), (0x5c80_0000, false, "rtl8411-2.fw"),
    ] {
        assert_eq!(corrections::file(version, slow), Some(name));
    }
    // Older ones, and those without a file
    for version in [0x2810_0000, 0x2c80_0000, 0x4800_0000, 0x5020_0000, 0x54b0_0000, 0] {
        assert_eq!(corrections::file(version, false), None, "{version:x}");
    }
}
/// With PATCHES=FOLDER, where the unpacked files are
#[test]
fn no_file_goes_to_an_address_that_does_not_exist() {
    let Ok(folder) = std::env::var("PATCHES") else {
        return println!("PATCHES is not set");
    };
    let gigabit = [0x4c00_0000, 0x5090_0000, 0x5c80_0000, 0x5410_0000, 0x54a0_0000];
    for (version, multigig) in gigabit.map(|v| (v, false)).into_iter().chain(MULTIGIG.map(|v| (v, true))) {
        for slow in [false, true] {
            let name = corrections::file(version, slow).unwrap();
            let patch = patch::Patch::read(&std::fs::read(format!("{folder}/{name}")).unwrap()).unwrap();
            assert_eq!(corrections::apply(&mut Model::new(version, multigig), &patch), Ok(()), "{name}");
        }
    }
}
