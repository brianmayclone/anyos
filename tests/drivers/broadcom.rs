//! The Broadcom start sequence, port and rings against a model of the chip.
//! rustc --edition 2021 --test tests/drivers/broadcom.rs && ./broadcom
#![allow(dead_code)]
extern crate alloc;

#[path = "."]
mod drivers {
    #[path = "."]
    pub mod network {
        #[path = "../../drivers/network/bus.rs"]
        pub mod bus;
        /// The rings on ordinary memory instead of pages from the kernel
        pub mod dma {
            pub struct Area(Vec<u32>);
            impl Area {
                pub fn allocate(pages: usize) -> Option<Self> {
                    Some(Self(vec![0; pages * 1024]))
                }
                pub fn dma(&self) -> u64 {
                    self.0.as_ptr() as u64
                }
                pub fn word(&self, offset: usize) -> *mut u32 {
                    assert!(offset % 4 == 0 && offset / 4 < self.0.len());
                    (self.0.as_ptr() as *mut u32).wrapping_add(offset / 4)
                }
            }
            pub struct Ring<D, const N: usize>(Vec<Box<[u8; 4096]>>, std::marker::PhantomData<D>);
            impl<D, const N: usize> Ring<D, N> {
                pub fn allocate() -> Option<Self> {
                    Some(Self((0..N).map(|_| Box::new([0xaa; 4096])).collect(), Default::default()))
                }
                pub fn buffer_address(&self, i: usize) -> u64 {
                    self.0[i].as_ptr() as u64
                }
                pub unsafe fn receive(&self, i: usize, len: usize, out: &mut Vec<Vec<u8>>) {
                    out.push(self.0[i][..len].to_vec());
                }
                pub unsafe fn transmit(&mut self, i: usize, data: &[u8]) {
                    self.0[i][..data.len()].copy_from_slice(data);
                }
            }
        }
        #[path = "."]
        pub mod broadcom {
            #[path = "../../drivers/network/broadcom/chip.rs"]
            pub mod chip;
            #[path = "../../drivers/network/broadcom/port.rs"]
            pub mod port;
            #[path = "../../drivers/network/broadcom/registers.rs"]
            pub mod registers;
            #[path = "../../drivers/network/broadcom/rings.rs"]
            pub mod rings;
        }
    }
}
use drivers::network::{
    broadcom::{chip::{self, Chip, Kind}, port::{self, Link}, registers::*, rings::{self, Rings}},
    bus::Bus,
    dma::Area,
};
use std::{cell::{Cell, RefCell}, collections::BTreeMap};

const MAC: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];

struct Model {
    regs: BTreeMap<u32, u32>,
    config: BTreeMap<u8, u32>,
    memory: BTreeMap<u32, u32>,
    port: [u16; 32],
    /// Speed and duplex in the result of the negotiation
    result: u16,
    cable: bool,
    now: Cell<u64>,
    /// No access before
    busy_until: u64,
    resets: u32,
    in_memory: bool,
    in_flash: bool,
    program: bool,
    dead: bool,
    /// A unit that never turns off by itself
    stuck: Option<u32>,
    port_works: bool,
    taken: usize,
    returned: usize,
    free_seen: usize,
    sent: RefCell<Vec<Vec<u8>>>,
}

impl Model {
    fn new(number: u32, device: u16) -> Self {
        let mut m = Self {
            regs: BTreeMap::new(), config: BTreeMap::new(), memory: BTreeMap::new(), port: [0; 32],
            result: 7, cable: true, now: Cell::new(0), busy_until: 0, resets: 0, in_memory: true,
            in_flash: true, program: true, dead: false, stuck: None, port_works: true, taken: 0,
            returned: 0, free_seen: 0, sent: RefCell::new(Vec::new()),
        };
        let short = number < 0x1_0000;
        m.config.insert(config::HOST, if short { number << 16 } else { 0xf000_0000 });
        let at = if chip::IDS_57765.contains(&device) { config::CHIP_57765 } else { config::CHIP };
        m.config.insert(at, number);
        // Power, then messages, then PCI Express
        for (at, value) in [(0x34, 0x48), (0x48, 0x5801), (0x58, 0x0081_a005), (0xa0, 0x10), (0xa8, 0x2830), (0xb0, 0x43)] {
            m.config.insert(at, value);
        }
        m.config.insert(config::COMMAND, 0x0010_0416);
        m.port[2] = 0x0362;
        // Left on by the firmware
        for unit in [RX_MODE, TX_MODE, READER, WRITER, REPORT] {
            m.regs.insert(unit, ON);
        }
        m
    }
    fn reset(&mut self) {
        self.resets += 1;
        let greeted = self.memory.get(&memory::GREETING) == Some(&GREETING);
        self.regs.clear();
        self.memory.clear();
        let number = self.config[&config::HOST] & 0xffff_0000;
        self.config.insert(config::HOST, number);
        for at in [config::COMMAND, 0xa8, 0xb0, 0x58] {
            self.config.insert(at, if at == 0x58 { 0x0080_a005 } else { 0 });
        }
        self.busy_until = self.now.get() + 90_000;
        if self.program && greeted {
            self.memory.insert(memory::GREETING, !GREETING);
        }
        if self.in_memory {
            self.memory.insert(memory::ADDRESS, 0x484b_0211);
            self.memory.insert(memory::ADDRESS + 4, 0x2233_4455);
        }
    }
    fn ready(&self) {
        assert!(self.now.get() >= self.busy_until, "touched during the reset");
    }
    fn open(&self) {
        self.ready();
        assert!(self.config[&config::COMMAND] & 2 != 0, "registers while memory access is off");
        assert!(self.config[&config::HOST] & HOST_WORD_SWAP != 0, "registers in the wrong order");
    }
    fn on(&self, unit: u32) -> bool {
        self.regs.get(&unit).is_some_and(|v| v & ON != 0)
    }
    fn port_access(&mut self, value: u32) -> u32 {
        assert_eq!(value >> 21 & 0x1f, 1, "wrong port");
        assert!(value & BUSY != 0);
        if !self.port_works {
            return value & !BUSY | 1 << 28;
        }
        let register = (value >> 16 & 0x1f) as usize;
        if value & 1 << 26 != 0 {
            self.port[register] = value as u16;
            if register == 0 {
                self.port[0] &= !(1 << 15);
            }
            return value & !BUSY;
        }
        let up = self.cable && self.port[0] & 1 << 12 != 0;
        let answer = match register {
            1 => 0x7949 | if up { 0x24 } else { 0 },
            0x19 => if up { self.result << 8 } else { 0 },
            _ => self.port[register],
        };
        value & 0xffff_0000 & !BUSY | u32::from(answer)
    }
    unsafe fn host(address: u64) -> *mut u32 {
        address as *mut u32
    }
    fn block(&self, at: u32) -> u64 {
        u64::from(self.memory[&at]) << 32 | u64::from(self.memory[&(at + 4)])
    }
    fn report(&self) -> *mut u32 {
        (u64::from(self.regs[&REPORT_ADDRESS]) << 32 | u64::from(self.regs[&(REPORT_ADDRESS + 4)])) as *mut u32
    }
    fn send_until(&mut self, end: u32) {
        assert!([SEND_DATA, SEND_ENTRY, SEND_SELECT, READER, TX_MODE].iter().all(|u| self.on(*u)));
        unsafe {
            let report = self.report();
            let mut at = report.add(4).read() >> 16;
            while at != end {
                let entry = Self::host(self.block(memory::SEND_RING) + u64::from(at) * 16);
                let address = u64::from(entry.read()) << 32 | u64::from(entry.add(1).read());
                let word = entry.add(2).read();
                assert_eq!(word & 0xffff, 4, "one piece, and the last");
                let data = std::slice::from_raw_parts(address as *const u8, (word >> 16) as usize);
                self.sent.borrow_mut().push(data.to_vec());
                at = (at + 1) % 512;
            }
            report.add(4).write(report.add(4).read() & 0xffff | at << 16);
        }
    }
    /// A frame from the cable. Without a free buffer it is lost.
    fn arrive(&mut self, data: &[u8], bad: bool) -> bool {
        let free = self.regs[&BOX_FREE] as usize;
        if self.free_seen == free {
            return false;
        }
        unsafe {
            let ring = u64::from(self.regs[&FREE_RING]) << 32 | u64::from(self.regs[&(FREE_RING + 4)]);
            let entry = Self::host(ring + self.free_seen as u64 * 32);
            let address = u64::from(entry.read()) << 32 | u64::from(entry.add(1).read());
            let place = entry.add(2).read();
            assert!(data.len() + 4 <= (place & 0xffff) as usize);
            std::ptr::copy_nonoverlapping(data.as_ptr(), address as *mut u8, data.len());
            let back = Self::host(self.block(memory::RETURN_RING) + self.taken as u64 * 32);
            back.add(2).write(place & 0xffff_0000 | (data.len() + 4) as u32);
            back.add(3).write(if bad { 4 | 1 << 10 } else { 4 });
            self.free_seen = (self.free_seen + 1) % 512;
            self.taken = (self.taken + 1) % self.returned;
            let report = self.report();
            report.add(1).write((report.add(1).read() + 1) & 0xff);
            report.add(4).write(report.add(4).read() & 0xffff_0000 | self.taken as u32);
        }
        true
    }
}
const BUSY: u32 = 1 << 29;

impl Bus for Model {
    fn read8(&self, _: u32) -> u8 {
        unreachable!()
    }
    fn read16(&self, _: u32) -> u16 {
        unreachable!()
    }
    fn read32(&self, at: u32) -> u32 {
        if self.dead {
            return u32::MAX;
        }
        self.open();
        if at >= MEMORY {
            return *self.memory.get(&(at - MEMORY)).unwrap_or(&0);
        }
        *self.regs.get(&at).unwrap_or(&0)
    }
    fn write8(&mut self, _: u32, _: u8) {
        unreachable!()
    }
    fn write16(&mut self, _: u32, _: u16) {
        unreachable!()
    }
    fn write32(&mut self, at: u32, value: u32) {
        if self.dead {
            return;
        }
        self.open();
        if at >= MEMORY {
            assert_eq!(self.config.get(&config::WINDOW).unwrap_or(&0), &0);
            self.memory.insert(at - MEMORY, value);
            return;
        }
        let value = match at {
            GENERAL if value & GENERAL_RESET != 0 => {
                assert!(value & GENERAL_KEEP_LINK != 0);
                return self.reset();
            }
            FLASH_LOCK if value == 2 => 1 << 9,
            FLASH_LOCK => 0,
            FLASH => {
                assert!(self.regs[&FLASH_ACCESS] & 1 != 0 && self.regs[&FLASH_LOCK] != 0);
                let word = match self.regs[&FLASH_ADDRESS] {
                    0x7c => 0x0000_0211,
                    0x80 => 0x2233_4455,
                    _ => panic!("elsewhere in the flash"),
                };
                self.regs.insert(FLASH_DATA, if self.in_flash { word } else { 0 });
                1 << 3
            }
            PORT_ACCESS => self.port_access(value),
            BOX_SEND => {
                self.regs.insert(at, value);
                if value != 0 || self.on(SEND_SELECT) {
                    self.send_until(value);
                }
                return;
            }
            _ if self.stuck == Some(at) => value | ON,
            _ => value,
        };
        self.regs.insert(at, value);
    }
    fn wait_us(&self, us: u64) {
        self.now.set(self.now.get() + us);
    }
}
impl Chip for Model {
    fn config(&self, at: u8) -> u32 {
        if self.dead {
            return u32::MAX;
        }
        self.ready();
        if at == config::WINDOW_DATA {
            return *self.memory.get(&self.config[&config::WINDOW]).unwrap_or(&0);
        }
        *self.config.get(&at).unwrap_or(&0)
    }
    fn set_config(&mut self, at: u8, value: u32) {
        if self.dead {
            return;
        }
        self.ready();
        match at {
            config::WINDOW_DATA => {
                let place = self.config[&config::WINDOW];
                self.memory.insert(place, value);
            }
            config::HOST => {
                let number = self.config[&at] & 0xffff_0000;
                self.config.insert(at, number | value & 0xffff);
            }
            _ => {
                self.config.insert(at, value);
            }
        }
    }
}

/// Number of the chip and device
const CHIPS: [(u32, u16); 8] = [
    (0xa002, 0x1673), (0xa200, 0x165a), (0xb002, 0x1693), (0x578_4100, 0x1698), (0x5778_0001, 0x1692),
    (0x5778_5000, 0x16b4), (0x5778_5100, 0x16b5), (0x5776_6001, 0x1686),
];

fn started(number: u32, device: u16) -> (Model, Kind, Rings) {
    let mut m = Model::new(number, device);
    let kind = chip::identify(&m, device).unwrap();
    m.returned = kind.returned();
    let mut rings = Rings::new(Area::allocate(rings::PAGES).unwrap(), kind.returned()).unwrap();
    assert_eq!(chip::start(&mut m, &kind, rings.places()), Ok(MAC));
    rings.open(&mut m);
    (m, kind, rings)
}

#[test]
fn every_family_starts_and_moves_frames() {
    for (number, device) in CHIPS {
        let (mut m, _, mut rings) = started(number, device);
        assert_eq!(m.resets, 1);
        assert!(chip::works(&m));
        // Bus mastering, message and link settings survive the reset.
        assert_eq!(m.config[&config::COMMAND] & 0xffff, 0x406);
        assert_eq!(m.config[&0x58], 0x0081_a005);
        assert_eq!(m.config[&0xa8] & 0x0810, 0);
        assert_eq!(m.config[&0xb0], 0x43);
        assert_eq!(m.regs[&ADDRESS], 0x0211);
        assert_eq!(m.regs[&(ADDRESS + 4)], 0x2233_4455);
        assert!(m.config[&config::HOST] & HOST_MASK != 0, "events before `listen`");
        chip::listen(&mut m, 0);
        assert!(m.config[&config::HOST] & HOST_MASK == 0);

        let mut out = Vec::new();
        // Several times around every ring
        for i in 0..3000u32 {
            let frame = [i.to_le_bytes(); 32].concat();
            assert!(rings.transmit(&mut m, &frame));
            assert_eq!(m.sent.borrow_mut().pop().unwrap(), frame);
            assert!(m.arrive(&frame, i % 7 == 0));
            if i % 50 == 49 {
                rings.receive(&mut m, &mut out);
            }
        }
        let good: Vec<u32> = (0..3000).filter(|i| i % 7 != 0).collect();
        assert_eq!(out.len(), good.len());
        assert!(out.iter().zip(good).all(|(f, i)| f.len() == 128 && f[..4] == i.to_le_bytes()));
        assert_eq!(rings.oldest(), None);
    }
}

#[test]
fn buffers_run_out_and_come_back() {
    let (mut m, _, mut rings) = started(0x5778_5100, 0x16b5);
    let mut out = Vec::new();
    for _ in 0..5 {
        let got = (0..400).filter(|_| m.arrive(&[1; 60], false)).count();
        assert_eq!(got, 255);
        rings.receive(&mut m, &mut out);
    }
    assert_eq!(out.len(), 5 * 255);
}

#[test]
fn a_chip_that_sends_nothing_fills_the_ring_only() {
    let (mut m, kind, mut rings) = started(0xb002, 0x1693);
    let report = m.report();
    let mut accepted = 0;
    while rings.transmit(&mut m, &[9; 14]) {
        // As if nothing had been sent
        unsafe { report.add(4).write(0) };
        accepted += 1;
        assert!(accepted < 1000);
    }
    assert_eq!((accepted, rings.oldest()), (128, Some(0)));
    assert!(m.sent.borrow().iter().all(|f| f.len() == 60 && f[14..] == [0; 46]));
    assert!(!rings.transmit(&mut m, &[]) && !rings.transmit(&mut m, &[0; 1519]));
    // Started anew
    chip::stop(&mut m, &kind);
    assert!(!chip::works(&m));
    rings.clear();
    chip::start(&mut m, &kind, rings.places()).unwrap();
    (m.free_seen, m.taken) = (0, 0);
    rings.open(&mut m);
    let mut out = Vec::new();
    assert!(rings.transmit(&mut m, &[7; 60]) && m.arrive(&[8; 60], false));
    rings.receive(&mut m, &mut out);
    assert_eq!((rings.oldest(), out), (None, vec![vec![8; 60]]));
}

#[test]
fn the_port_sets_speed_and_duplex() {
    let (mut m, _, _) = started(0x5776_6001, 0x1686);
    for (result, gigabit, full, mode) in [(7, true, true, 8), (6, true, false, 10), (5, false, true, 4), (1, false, false, 6)] {
        m.result = result;
        let link = port::link(&mut m).unwrap();
        assert_eq!(link, Link { gigabit, full });
        chip::follow(&mut m, link);
        assert_eq!(m.regs[&MAC_MODE] & 0xe, mode);
        assert_eq!(m.regs[&MAC_MODE] & 0x00e0_0000, 0x00e0_0000);
    }
    m.cable = false;
    assert_eq!(port::link(&mut m), None);
    // Those for 100 Mbit/s do not offer more.
    assert_eq!(started(0x5778_5100, 0x16b2).0.port[9], 0);
    assert_eq!(started(0x5778_5100, 0x16b5).0.port[9], 0x300);
}

#[test]
fn the_address_is_found_elsewhere() {
    for (in_flash, result) in [(true, Ok(MAC)), (false, Err("no usable address"))] {
        let mut m = Model::new(0xb002, 0x1693);
        (m.in_memory, m.in_flash) = (false, in_flash);
        let kind = chip::identify(&m, 0x1693).unwrap();
        let rings = Rings::new(Area::allocate(rings::PAGES).unwrap(), kind.returned()).unwrap();
        assert_eq!(chip::start(&mut m, &kind, rings.places()), result);
    }
}

#[test]
fn faults_end_the_start_in_time() {
    let run = |change: fn(&mut Model)| {
        let mut m = Model::new(0x5778_0001, 0x1692);
        let kind = chip::identify(&m, 0x1692).unwrap();
        let rings = Rings::new(Area::allocate(rings::PAGES).unwrap(), kind.returned()).unwrap();
        change(&mut m);
        let result = chip::start(&mut m, &kind, rings.places());
        chip::stop(&mut m, &kind);
        assert!(m.now.get() < 5_000_000, "{} us", m.now.get());
        assert!(m.dead || !chip::works(&m));
        result
    };
    assert_eq!(run(|m| m.dead = true), Err("the chip does not answer"));
    assert_eq!(run(|m| m.port_works = false), Err("the port does not answer"));
    assert_eq!(run(|m| m.stuck = Some(REPORT)), Err("the reports of the chip did not stop"));
    // Without a program in the chip it goes on.
    assert_eq!(run(|m| m.program = false), Ok(MAC));
}

#[test]
fn chips_with_a_second_processor_are_refused() {
    for (number, device) in [(0x576_1100, 0x1681), (0x571_9001, 0x1657), (0x4201, 0x1677)] {
        assert!(chip::identify(&Model::new(number, device), device).is_err());
    }
}
