//! The nForce start sequence, port and rings against a model of the chip.
//! rustc --edition 2021 --test tests/drivers/nforce.rs && ./nforce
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
            pub struct Ring<D, const N: usize>(Box<[[u32; 4]; 256]>, Vec<Box<[u8; 4096]>>, std::marker::PhantomData<D>);
            impl<D, const N: usize> Ring<D, N> {
                pub fn allocate() -> Option<Self> {
                    let buffers = (0..N).map(|_| Box::new([0xaa; 4096])).collect();
                    Some(Self(Box::new([[0; 4]; 256]), buffers, Default::default()))
                }
                pub fn dma_base(&self) -> u64 {
                    self.0.as_ptr() as u64
                }
                pub fn descriptor(&self, i: usize) -> *mut D {
                    assert!(i < N);
                    (self.0.as_ptr() as *mut D).wrapping_add(i)
                }
                pub fn buffer_address(&self, i: usize) -> u64 {
                    self.1[i].as_ptr() as u64
                }
                pub fn buffer_ptr(&self, i: usize) -> *mut u8 {
                    self.1[i].as_ptr() as *mut u8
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
        pub mod nforce {
            #[path = "../../drivers/network/nforce/chip.rs"]
            pub mod chip;
            #[path = "../../drivers/network/nforce/port.rs"]
            pub mod port;
            #[path = "../../drivers/network/nforce/registers.rs"]
            pub mod registers;
            #[path = "../../drivers/network/nforce/rings.rs"]
            pub mod rings;
        }
    }
}
use drivers::network::{
    bus::Bus,
    nforce::{chip::{self, Chip}, port::{self, Link}, registers::*, rings::Rings},
};
use std::cell::{Cell, RefCell};

const MAC: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];
const N: usize = 128;
const ALL: [(u16, &str); 29] = [
    (0x268, "MCP51"), (0x269, "MCP51"), (0x372, "MCP55"), (0x373, "MCP55"), (0x3e5, "MCP61"), (0x3e6, "MCP61"),
    (0x3ee, "MCP61"), (0x3ef, "MCP61"), (0x450, "MCP65"), (0x451, "MCP65"), (0x452, "MCP65"), (0x453, "MCP65"),
    (0x54c, "MCP67"), (0x54d, "MCP67"), (0x54e, "MCP67"), (0x54f, "MCP67"), (0x7dc, "MCP73"), (0x7dd, "MCP73"),
    (0x7de, "MCP73"), (0x7df, "MCP73"), (0x760, "MCP77"), (0x761, "MCP77"), (0x762, "MCP77"), (0x763, "MCP77"),
    (0xab0, "MCP79"), (0xab1, "MCP79"), (0xab2, "MCP79"), (0xab3, "MCP79"), (0xd7d, "MCP89"),
];
const GENERIC: [u16; 2] = [0x0141, 0x0cb0];
const RTL8211B: [u16; 2] = [0x001c, 0xc912];
const RTL8201: [u16; 2] = [0x0000, 0x8201];
const E3016: [u16; 2] = [0x0141, 0x0e20];

struct Model {
    regs: RefCell<Vec<u32>>,
    port: [u16; 32],
    /// Writes to the port: page, register, value
    written: Vec<(u16, u32, u16)>,
    page: u16,
    at: u32,
    port_works: bool,
    reset_ends: bool,
    cable: bool,
    dead: bool,
    accepts: bool,
    answers: bool,
    kicks: u32,
    now: Cell<u64>,
    port_resets: u32,
    outside_resets: u32,
    rx: usize,
    tx: usize,
    sent: Vec<Vec<u8>>,
}
impl Model {
    fn new(id: [u16; 2]) -> Self {
        let mut port = [0; 32];
        port[0] = 0x0c00; // Without power and not connected
        port[1] = 0x7949;
        (port[2], port[3]) = (id[0], id[1]);
        port[4] = 0x0c01;
        (port[5], port[6], port[10]) = (0x41e1, 1, 0x0800);
        let m = Self {
            regs: RefCell::new(vec![0; 0x604 / 4]), port, written: vec![], page: 0, at: 1, port_works: true,
            reset_ends: true, cable: true, dead: false, accepts: true, answers: true, kicks: 0,
            now: Cell::new(0), port_resets: 0, outside_resets: 0, rx: 0, tx: 0, sent: vec![],
        };
        m.set(ADDRESS, 0x33221102);
        m.set(ADDRESS + 4, 0x5544);
        m.set(PORT_KIND, RGMII);
        // Left running by the firmware, with its clocks off
        m.set(SENDER, 1);
        m.set(RECEIVER, 1);
        m.set(POWER_2, 0x0f15);
        m
    }
    fn get(&self, at: u32) -> u32 {
        self.regs.borrow()[at as usize / 4]
    }
    fn set(&self, at: u32, value: u32) {
        self.regs.borrow_mut()[at as usize / 4] = value;
    }
    fn status(&self) -> u16 {
        let on = self.cable && self.port[0] & 0x0c00 == 0;
        self.port[1] | if on { 0x24 } else { 0 }
    }
    fn entry(&self, ring: u32, i: usize) -> *mut u32 {
        let high = if ring == SEND_RING { SEND_RING_HIGH } else { RECEIVE_RING_HIGH };
        let base = u64::from(self.get(high)) << 32 | u64::from(self.get(ring));
        (base as *mut u32).wrapping_add(i * 4)
    }
    /// Send what the driver has handed over, `most` frames at most.
    fn send(&mut self, most: usize) -> usize {
        for n in 0..most {
            unsafe {
                let e = self.entry(SEND_RING, self.tx);
                let state = *e.add(3);
                if state >> 31 == 0 {
                    return n;
                }
                assert_ne!(state & 1 << 29, 0);
                let data = (u64::from(*e) << 32 | u64::from(*e.add(1))) as *const u8;
                self.sent.push(std::slice::from_raw_parts(data, (state & 0x3fff) as usize + 1).to_vec());
                *e.add(3) = state & !(1 << 31);
            }
            self.tx = (self.tx + 1) % N;
        }
        most
    }
    fn waiting(&self) -> usize {
        (0..N).filter(|i| unsafe { *self.entry(SEND_RING, *i).add(3) } >> 31 != 0).count()
    }
    fn arrive(&mut self, frame: &[u8], state: u32) -> bool {
        unsafe {
            let e = self.entry(RECEIVE_RING, self.rx);
            if *e.add(3) >> 31 == 0 {
                return false;
            }
            assert_eq!(*e.add(3) & 0x3fff, self.get(BUFFER));
            let to = (u64::from(*e) << 32 | u64::from(*e.add(1))) as *mut u8;
            std::ptr::copy_nonoverlapping(frame.as_ptr(), to, frame.len());
            *e.add(1) = 0x1_1234; // The place of the tag, at random
            *e.add(3) = state | frame.len() as u32;
        }
        self.rx = (self.rx + 1) % N;
        true
    }
}
impl Bus for Model {
    fn read8(&self, _: u32) -> u8 {
        unreachable!()
    }
    fn read16(&self, _: u32) -> u16 {
        unreachable!()
    }
    fn write8(&mut self, _: u32, _: u8) {
        unreachable!()
    }
    fn write16(&mut self, _: u32, _: u16) {
        unreachable!()
    }
    fn read32(&self, at: u32) -> u32 {
        if self.dead { u32::MAX } else { self.get(at) }
    }
    fn write32(&mut self, at: u32, value: u32) {
        assert!(at % 4 == 0 && at <= POWER_2);
        if self.dead {
            return;
        }
        match at {
            EVENTS | PORT_EVENTS => return self.set(at, self.get(at) & !value),
            RESET if value == 0xf3 => {
                assert_eq!((self.get(SENDER) | self.get(RECEIVER)) & 1, 0, "reset while it runs");
                for reg in [ADDRESS, ADDRESS + 4, SEND_POLL, RING_SIZES, SPEED] {
                    self.set(reg, 0);
                }
            }
            SEND_RING | RECEIVE_RING | RING_SIZES | BUFFER => {
                assert_eq!((self.get(SENDER) | self.get(RECEIVER)) & 1, 0, "rings changed while it runs");
            }
            SENDER => {
                let old = self.get(at);
                assert!(old & 1 == 0 || value & 1 != 0 || self.get(DUPLEX) & 1 == 0, "stopped with pauses on");
                if (old ^ value) & 1 << 20 != 0 && self.answers {
                    return self.set(at, value ^ 1 << 16);
                }
            }
            MOVER => {
                self.kicks += value & 1;
                if value & 2 != 0 && self.accepts {
                    self.set(UNNAMED_5, 1 << 31);
                }
                if value & 0x10 != 0 {
                    (self.rx, self.tx) = (0, 0);
                }
            }
            POWER_2 => {
                self.outside_resets += u32::from(value & 4 != 0);
            }
            PORT_COMMAND => {
                if value == PORT_BUSY {
                    return self.set(at, 0);
                }
                if !self.port_works {
                    return self.set(at, value | PORT_BUSY);
                }
                let (address, reg) = (value >> 5 & 31, value & 31);
                if address != self.at {
                    self.set(PORT_DATA, 0xffff);
                    self.set(PORT_EVENTS, 1);
                } else if value & 1 << 10 != 0 {
                    let mut data = self.get(PORT_DATA) as u16;
                    self.written.push((self.page, reg, data));
                    if reg == 31 {
                        self.page = data;
                    } else if self.page != 0 {
                        return self.set(at, value);
                    }
                    if reg == 0 && data & 0x8000 != 0 {
                        self.port_resets += 1;
                        self.port[4] |= 0x0c00;
                        data &= if self.reset_ends { !0x8000 } else { !0 };
                    }
                    self.port[reg as usize] = data;
                } else {
                    let data = match reg {
                        1 if self.page == 0 => self.status(),
                        _ if self.page == 0 => self.port[reg as usize],
                        _ => 0,
                    };
                    self.set(PORT_DATA, data.into());
                }
            }
            _ => {}
        }
        self.set(at, value);
    }
    fn wait_us(&self, us: u64) {
        self.now.set(self.now.get() + us);
    }
}

fn try_start(m: &mut Model, id: u16, revision: u8) -> Result<(Chip, Rings), &'static str> {
    let kind = chip::kind(id, revision).unwrap();
    let chip = chip::take_over(m, kind)?;
    assert_eq!((m.get(EVENT_MASK), m.get(MESSAGE_MASK)), (0, 0));
    let mac = chip::address(m, &kind).ok_or("address")?;
    assert_eq!(mac, MAC);
    let rings = Rings::new(kind.limit).unwrap();
    chip::start(m, &chip, &rings.places(), mac)?;
    Ok((chip, rings))
}
fn started(id: u16, port: [u16; 2]) -> (Model, Chip, Rings) {
    let mut m = Model::new(port);
    if matches!(id, 0x268 | 0x372) {
        m.set(ADDRESS, 0x22334455);
        m.set(ADDRESS + 4, 0x0211);
    }
    let (chip, rings) = try_start(&mut m, id, 0xa1).unwrap();
    (m, chip, rings)
}
fn connected(id: u16) -> (Model, Chip, Rings) {
    let (mut m, chip, rings) = started(id, GENERIC);
    let link = port::link(&mut m, &chip.port);
    assert_eq!(link, Some(Link { speed: 1000, full: true, agreed: true }));
    chip::follow(&mut m, &chip, link);
    (m, chip, rings)
}

#[test]
fn every_chip_starts() {
    for (id, name) in ALL {
        assert_eq!(chip::kind(id, 0xa1).unwrap().name, name);
        let mut m = Model::new(GENERIC);
        let reversed = matches!(name, "MCP51" | "MCP55");
        if reversed {
            m.set(ADDRESS, 0x22334455);
            m.set(ADDRESS + 4, 0x0211);
        }
        let (chip, _rings) = try_start(&mut m, id, 0xa1).unwrap();
        assert!(chip::works(&m) && !chip.shared);
        assert_eq!((m.get(ADDRESS), m.get(ADDRESS + 4)), (0x33221102, 0x5544));
        assert_eq!(m.get(SEND_POLL), if reversed { IN_ORDER } else { 0 });
        assert_eq!(m.get(RING_SIZES), 0x7f_007f);
        assert_eq!(m.get(POWER_2), 0, "clocks are off");
        assert_eq!(m.get(ADAPTER), 1 << 24 | 0x14_0000);
        assert_eq!(m.get(EVENT_MASK), 0);
        assert_eq!(m.get(PAUSE), 0x0fff_0080);
        assert_eq!(m.get(DUPLEX) & 1, 0);
        assert_eq!((m.port[0] & 0x9e00, m.port[4], m.port[9]), (0x1200, 0x01e1, 0x0200));
        chip::listen(&mut m);
        assert_eq!(m.get(EVENT_MASK), WANTED);
        // The next driver finds what the firmware had left.
        chip::stop(&mut m, &chip);
        assert_eq!((m.get(SENDER) | m.get(RECEIVER)) & 1, 0);
        chip::hand_back(&mut m, &chip, MAC);
        assert_eq!(chip::address(&m, &chip.kind), Some(MAC));
        assert_eq!(m.get(SEND_POLL) & IN_ORDER, 0);
    }
    for id in [0x01c3, 0x0066, 0x0056, 0x0057, 0x0037, 0x0ab4, 0xffff] {
        assert!(chip::kind(id, 0xa1).is_none());
    }
    // Set for revision A3 and later
    for (revision, bit) in [(0xa2, 0), (0xa3, 1)] {
        let mut m = Model::new(GENERIC);
        m.set(SEND_POLL, IN_ORDER);
        let _rings = try_start(&mut m, 0x268, revision).unwrap();
        assert_eq!(m.get(POWER_2), bit);
    }
}

#[test]
fn faults_end_the_start_in_time() {
    let fails = |change: fn(&mut Model)| {
        let mut m = Model::new(GENERIC);
        change(&mut m);
        let result = try_start(&mut m, 0x760, 0xa1);
        assert!(result.is_err());
        assert!(m.now.get() < 3_000_000, "{}", m.now.get());
    };
    fails(|m| m.dead = true);
    fails(|m| m.port_works = false);
    fails(|m| m.reset_ends = false);
    fails(|m| m.accepts = false);
    fails(|m| m.port[2..4].fill(0xffff));
    let kind = chip::kind(0x760, 0xa1).unwrap();
    for (low, high) in [(0, 0), (0x67452301, 0xab89), (u32::MAX, 0xffff)] {
        let m = Model::new(GENERIC);
        m.set(ADDRESS, low);
        m.set(ADDRESS + 4, high);
        assert_eq!(chip::address(&m, &kind), None);
    }
}

#[test]
fn a_port_at_any_address_is_found() {
    for at in [0, 1, 17, 31] {
        let mut m = Model::new(GENERIC);
        m.at = at;
        let (chip, _rings) = try_start(&mut m, 0x7dc, 0xa1).unwrap();
        assert_eq!(chip.port.address, at);
        assert_eq!(m.get(ADAPTER) >> 24, at);
    }
}

#[test]
fn ports_get_their_corrections() {
    let (m, ..) = started(0x760, RTL8211B);
    let calibration = m.written.iter().filter(|w| **w == (1, 19, 0xad17)).count();
    assert_eq!((calibration, m.port_resets, m.outside_resets), (2, 1, 0));

    // The later RTL8211 is reset from outside only.
    let mut m = Model::new(RTL8211B);
    m.port[23] = 1;
    let _rings = try_start(&mut m, 0x760, 0xa1).unwrap();
    assert_eq!((m.port_resets, m.outside_resets), (0, 1));
    assert!(m.written.contains(&(5, 1, 0x0200)));
    assert_eq!((m.port[17] & 8, m.page), (8, 0));

    for (id, helps) in [(0x760, 0x1000), (0x7dc, 0)] {
        let (m, ..) = started(id, RTL8201);
        assert_eq!(m.port[17] & 0x1000, helps);
        assert!(m.written.contains(&(1, 25, 1)));
        assert_eq!(m.page, 0);
    }
    let mut m = Model::new(E3016);
    m.port[28] = 0x0ff0;
    let _rings = try_start(&mut m, 0x7dc, 0xa1).unwrap();
    assert_eq!(m.port[28], 0x0cf0);
}

#[test]
fn speed_and_duplex_follow_the_port() {
    // Partner, its gigabit, then the link and the registers for it
    let cases = [
        (0x41e1, 0x0800, 1000, true, 0x1_0032, 2, 0x14_050f, 0xfe0_8000),
        (0x41e1, 0, 100, true, 0x1_0064, 1, 0x16_070f, 0x1e0_8000),
        (0x40a1, 0, 100, false, 0x1_0064, 0x101, 0x16_070f, 0x1e0_8000),
        (0x4061, 0, 10, true, 0x1_03e8, 0, 0x16_070f, 0x1e0_8000),
        (0x4021, 0, 10, false, 0x1_03e8, 0x100, 0x16_070f, 0x1e0_8000),
    ];
    let (mut m, chip, _rings) = started(0xab0, GENERIC);
    for (partner, gigabit, speed, full, word, kind, gap, mark) in cases {
        (m.port[5], m.port[10]) = (partner, gigabit);
        let link = port::link(&mut m, &chip.port);
        assert_eq!(link, Some(Link { speed, full, agreed: true }));
        let kicks = m.kicks;
        chip::follow(&mut m, &chip, link);
        assert_eq!(m.get(SPEED), word);
        assert_eq!(m.get(PORT_KIND), RGMII | kind);
        assert_eq!((m.get(SEND_GAP), m.get(WATERMARK)), (gap, mark));
        assert_eq!(m.get(DUPLEX), 0x3b_0f3c | u32::from(!full) << 1);
        assert_eq!(m.get(SLOT) & 0x3_ff00, if speed == 1000 { 0x3_ff00 } else { 0x7f00 });
        assert!(chip::works(&m) && m.kicks == kicks + 1);
    }
    // An old hub that does not negotiate
    (m.port[5], m.port[6]) = (0x0080, 0);
    let link = port::link(&mut m, &chip.port);
    assert_eq!(link, Some(Link { speed: 100, full: false, agreed: false }));
    chip::follow(&mut m, &chip, link);
    assert_eq!(m.get(SEND_GAP), 0x16_300f);
    m.cable = false;
    assert_eq!(port::link(&mut m, &chip.port), None);
    m.dead = true;
    assert_eq!(port::link(&mut m, &chip.port), None);
    assert!(chip::gone(&m));
}

#[test]
fn the_management_keeps_its_way_through() {
    const ACTIVE: u32 = 1 << 30 | 1 << 18;
    // Version, whether it is in use, and what follows from that
    for (version, uses, shared) in [(0, 0, true), (8, 1 << 17, true), (8, 0, false)] {
        let mut m = Model::new(GENERIC);
        m.set(SENDER, ACTIVE | 1);
        m.set(VERSION, version);
        m.set(MANAGEMENT, uses);
        let kind = chip::kind(0x760, 0xa1).unwrap();
        let chip = chip::take_over(&mut m, kind).unwrap();
        assert_eq!(chip.shared, shared);
        assert_eq!(m.get(SENDER) & 1 != 0, shared, "the management was stopped");
        assert_eq!(m.get(SENDER) & PATH_OFF != 0, shared);
        assert_eq!(m.get(RECEIVER) & PATH_OFF != 0, shared);
        chip::hand_back(&mut m, &chip, MAC);
        assert_eq!(m.get(SENDER) & 0xf000, 0);
    }
    // Without a port the driver gives up, and the management goes on.
    let mut m = Model::new([0xffff; 2]);
    m.set(SENDER, ACTIVE | 1);
    assert!(chip::take_over(&mut m, chip::kind(0x760, 0xa1).unwrap()).is_err());
    assert_eq!(m.get(SENDER) & 0xf000, 0);
    // One that holds on to the adapter or does not answer
    for change in [(|m| m.set(SENDER, ACTIVE | 0x100)) as fn(&mut Model), |m| m.answers = false] {
        let mut m = Model::new(GENERIC);
        m.set(SENDER, ACTIVE);
        change(&mut m);
        let (chip, _rings) = try_start(&mut m, 0x760, 0xa1).unwrap();
        assert!(!chip.shared && chip::works(&m));
        assert!(m.now.get() < 3_000_000);
    }
}

#[test]
fn frames_are_sent_in_order_and_not_too_many_at_once() {
    for (id, revision, limit) in [(0x760, 0xa1, 16), (0x760, 0xa2, 127), (0x7dc, 0xa1, 127), (0x450, 0xb1, 16)] {
        let mut m = Model::new(GENERIC);
        let (_chip, mut rings) = try_start(&mut m, id, revision).unwrap();
        let mut told = 0u32;
        for _ in 0..5 {
            let mut sent = 0;
            while rings.transmit(&mut m, &[&told.to_le_bytes()[..], &[7; 96]].concat()) {
                (told, sent) = (told + 1, sent + 1);
            }
            assert_eq!((sent, m.waiting()), (127, limit), "{id:x}");
            // The rest follows as the chip gets through.
            while m.send(5) != 0 {
                rings.receive(&mut m, &mut vec![]);
                assert!(m.waiting() <= limit);
            }
            assert_eq!(rings.oldest(), None);
        }
        assert_eq!(m.sent.len(), told as usize);
        assert!(m.sent.iter().enumerate().all(|(i, f)| f.len() == 100 && f[..4] == (i as u32).to_le_bytes()));
    }
}

#[test]
fn lengths_of_sent_frames() {
    let (mut m, _chip, mut rings) = connected(0xab0);
    assert!(!rings.transmit(&mut m, &[]) && !rings.transmit(&mut m, &[0; 1519]));
    for length in [1, 59, 60, 61, 1514, 1518] {
        let kicks = m.kicks;
        assert!(rings.transmit(&mut m, &vec![9; length]));
        assert_eq!(m.kicks, kicks + 1);
        assert_eq!(m.send(9), 1);
        let frame = m.sent.pop().unwrap();
        assert_eq!(frame.len(), length.max(60));
        assert!(frame[..length].iter().all(|b| *b == 9) && frame[length..].iter().all(|b| *b == 0));
    }
    // The watch needs the oldest one that stays.
    assert!(rings.transmit(&mut m, &[1; 60]));
    rings.receive(&mut m, &mut vec![]);
    assert!(rings.oldest().is_some());
}

#[test]
fn received_frames_arrive_whole_or_not_at_all() {
    const GOOD: u32 = 1 << 29;
    const BAD: u32 = 1 << 30 | GOOD;
    let (mut m, _chip, mut rings) = connected(0xab0);
    let mut out = vec![];
    for round in 0..3 {
        // The ring runs full and loses what comes after that.
        for i in 0..N {
            assert!(m.arrive(&[i as u8 ^ round; 80], GOOD));
        }
        assert!(!m.arrive(&[0; 80], GOOD));
        rings.receive(&mut m, &mut out);
        assert_eq!(out.len(), N);
        assert!(out.drain(..).enumerate().all(|(i, f)| f == [i as u8 ^ round; 80]));
    }
    let mut frame = [3; 100];
    let mut one = |m: &mut Model, frame: &[u8], state| {
        assert!(m.arrive(frame, state));
        rings.receive(m, &mut out);
        out.pop().map(|f| f.len())
    };
    assert_eq!(one(&mut m, &frame, GOOD), Some(100));
    assert_eq!(one(&mut m, &frame, 0), None);
    assert_eq!(one(&mut m, &frame[..13], GOOD), None);
    assert_eq!(one(&mut m, &[0; 1519], GOOD), None);
    for bit in [18, 19, 20, 22, 23] {
        assert_eq!(one(&mut m, &frame, BAD | 1 << bit), None);
    }
    assert_eq!(one(&mut m, &frame, BAD | 1 << 24), Some(100));
    assert_eq!(one(&mut m, &frame, BAD | 1 << 24 | 1 << 25), Some(99));
    assert_eq!(one(&mut m, &frame, BAD | 1 << 24 | 1 << 22), None);
    // Length in the frame, then a protocol in the same place
    frame[12..14].copy_from_slice(&[0, 200]);
    assert_eq!(one(&mut m, &frame, BAD | 1 << 21), None);
    frame[12..14].copy_from_slice(&[8, 0]);
    assert_eq!(one(&mut m, &frame, BAD | 1 << 21), Some(100));
}

#[test]
fn a_chip_starts_again_with_empty_rings() {
    let (mut m, chip, mut rings) = connected(0x372);
    for _ in 0..40 {
        assert!(rings.transmit(&mut m, &[5; 60]));
    }
    m.arrive(&[1; 60], 1 << 29);
    m.set(ADAPTER, 0);
    assert!(!chip::works(&m));
    // Sleep takes the address, but the driver remembers it.
    m.set(ADDRESS, 0);
    m.set(SEND_POLL, 0);
    chip::stop(&mut m, &chip);
    rings.clear();
    chip::start(&mut m, &chip, &rings.places(), MAC).unwrap();
    assert!(chip::works(&m) && rings.oldest().is_none());
    assert_eq!((m.get(ADDRESS), m.get(SEND_POLL)), (0x33221102, IN_ORDER));
    assert!(m.arrive(&[6; 60], 1 << 29) && rings.transmit(&mut m, &[7; 60]));
    let mut out = vec![];
    rings.receive(&mut m, &mut out);
    assert_eq!((out, m.send(9)), (vec![vec![6; 60]], 1));
}

#[test]
fn interrupts_of_other_devices_are_left_alone() {
    let (mut m, ..) = connected(0xab0);
    chip::listen(&mut m);
    assert_eq!(chip::event(&mut m), 0);
    m.set(EVENTS, 0x20);
    assert_eq!(chip::event(&mut m), 0);
    m.set(EVENTS, 0x12);
    assert_eq!((chip::event(&mut m), m.get(EVENTS)), (0x12, 0));
    m.set(EVENTS, 0x8000);
    assert_eq!(chip::event(&mut m) & BROKEN, 0x8000);
    m.dead = true;
    assert_eq!(chip::event(&mut m), 0);
}
