//! The Yukon 2 start sequence, port and rings against a model of the chip.
//! rustc --edition 2021 --test tests/drivers/yukon.rs && ./yukon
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
        pub mod yukon {
            #[path = "../../drivers/network/yukon/chip.rs"]
            pub mod chip;
            #[path = "../../drivers/network/yukon/port.rs"]
            pub mod port;
            #[path = "../../drivers/network/yukon/registers.rs"]
            pub mod registers;
            #[path = "../../drivers/network/yukon/rings.rs"]
            pub mod rings;
        }
    }
}
use drivers::network::{
    bus::Bus,
    dma::Area,
    yukon::{chip::{self, Family, Kind}, port::{self, Link}, registers::*, rings::{self, Rings}},
};
use std::cell::{Cell, RefCell};

const MAC: [u8; 6] = [2, 0x11, 0x22, 0x33, 0x44, 0x55];
/// Identity of the port in its third register
const PORT_1111: u16 = 0x0cc0;
const PORT_1149: u16 = 0x0cb0;
const PORT_3082: u16 = 0x0c80;
const PORT_3016: u16 = 0x0e60;

struct Model {
    regs: RefCell<Vec<u8>>,
    id: u8,
    revision: u8,
    memory: u8,
    port: [u16; 32],
    /// Pages other than the first
    pages: Vec<(u16, u32, u16)>,
    port_works: bool,
    cable: bool,
    dead: bool,
    clocks: bool,
    in_reset: bool,
    resets: u32,
    stuck: bool,
    now: Cell<u64>,
    asked: Cell<bool>,
    held_back: Cell<bool>,
    // What the chip has done with the rings
    rx: usize,
    tx: usize,
    report: usize,
    sent: Vec<Vec<u8>>,
    order: Vec<u32>,
}

impl Model {
    fn new(id: u8, revision: u8, memory: u8, identity: u16) -> Self {
        let mut port = [0; 32];
        port[0] = 0x1940; // Without power and not connected
        port[3] = identity;
        Self {
            regs: RefCell::new(vec![0; 0x4000]), id, revision, memory, port, pages: vec![], port_works: true,
            cable: true, dead: false, clocks: false, in_reset: false, resets: 0, stuck: false,
            now: Cell::new(0), asked: Cell::new(false), held_back: Cell::new(false), rx: 0, tx: 0,
            report: 0, sent: vec![], order: vec![],
        }
    }
    fn raw(&self, at: u32, size: usize) -> u32 {
        let regs = self.regs.borrow();
        (0..size).fold(0, |v, i| v | u32::from(regs[at as usize + i]) << (8 * i))
    }
    fn set(&self, at: u32, size: usize, value: u32) {
        let mut regs = self.regs.borrow_mut();
        for i in 0..size {
            regs[at as usize + i] = (value >> (8 * i)) as u8;
        }
    }
    fn get(&self, at: u32, size: usize) -> u32 {
        if self.dead {
            return u32::MAX >> (32 - 8 * size);
        }
        assert!(at as usize % size == 0, "crooked access to {at:#x}");
        match at {
            WHO => u32::from_le_bytes([0, b'T', self.revision << 4, self.id]),
            MEDIUM => b'T'.into(),
            REVISION | CHIP => {
                assert!(self.clocks, "identity without clocks");
                if at == CHIP { self.id.into() } else { u32::from(self.revision << 4) }
            }
            MEMORY => self.memory.into(),
            EVENTS => {
                self.held_back.set(true);
                self.raw(at, size)
            }
            PORT_COMMAND => {
                if !self.port_works {
                    return 1 << 3;
                }
                self.raw(at, size) | 1 << 4
            }
            PORT_DATA if self.asked.get() => {
                let reg = self.raw(PORT_COMMAND, 2) >> 6 & 0x1f;
                self.port_register(reg).into()
            }
            _ if (ADDRESS..ADDRESS + 6).contains(&at) => MAC[(at - ADDRESS) as usize].into(),
            _ if at == SEND.state() => self.raw(at, size) | if self.stuck { 0 } else { MOVER_IDLE },
            _ => self.raw(at, size),
        }
    }
    fn port_register(&self, reg: u32) -> u16 {
        match reg {
            1 => 0x7949 | u16::from(self.cable && self.port[0] & 0x0c00 == 0) << 2,
            _ => self.port[reg as usize],
        }
    }
    fn put(&mut self, at: u32, size: usize, value: u32) {
        if self.dead {
            return;
        }
        assert!(at as usize % size == 0, "crooked access to {at:#x}");
        if at == CONTROL {
            if value & 1 != 0 {
                self.regs.borrow_mut()[0x200..0x2c00].fill(0);
                self.in_reset = true;
                self.resets += 1;
            }
            if value & 2 != 0 {
                self.in_reset = false;
            }
            return;
        }
        assert!(!self.in_reset || at == CONFIG_WRITE || at == CONFIG + 0x80, "write to {at:#x} during the reset");
        self.order.push(at);
        match at {
            _ if (CONFIG..CONFIG + 0x400).contains(&at) => {
                assert!(self.raw(CONFIG_WRITE, 1) & 2 != 0, "configuration is locked: {at:#x}");
                self.clocks |= at == CONFIG + 0x80;
                self.set(at, size, value);
            }
            PORT_COMMAND => {
                self.set(at, size, value);
                let (reg, data) = ((value >> 6 & 0x1f) as usize, self.raw(PORT_DATA, 2) as u16);
                self.asked.set(value & 1 << 5 != 0);
                if value & 1 << 5 == 0 {
                    if self.port[22] != 0 && reg != 22 {
                        self.pages.push((self.port[22], reg as u32, data));
                        return;
                    }
                    self.port[reg] = if reg == 0 { data & !0x8200 } else { data };
                }
            }
            RELEASE => self.held_back.set(value != 2),
            REPORT if value & REPORT_SEEN != 0 => self.set(EVENTS, 4, 0),
            // Control registers whose bits set and clear each other
            RX_FIFO | TX_FIFO | REPORT => {
                let old = if value & 1 != 0 { 0 } else { self.raw(at, 4) };
                self.set(at, 4, old | value);
            }
            _ => {
                self.set(at, size, value);
                if at == SEND.put() {
                    self.send();
                }
            }
        }
    }
    fn place(&self, queue: Queue) -> u64 {
        assert!(self.raw(queue.fetcher(), 4) == 1 << 3, "the ring is off");
        u64::from(self.raw(queue.place(), 4)) | u64::from(self.raw(queue.place() + 4, 4)) << 32
    }
    /// The next frame of a ring: address and control
    fn fetch(&mut self, queue: Queue, at: usize) -> (u64, u32) {
        let ring = self.place(queue) as *const [u32; 2];
        let last = self.raw(queue.last(), 2) as usize;
        assert_eq!(last, 255);
        let [upper, address] = [at * 2, at * 2 + 1].map(|i| unsafe { ring.add(i).read_volatile() });
        assert_eq!(upper[1], 0xa100_0000, "upper half of the address");
        assert_eq!(address[1] >> 24, 0xc1, "not a frame of the driver");
        (u64::from(upper[0]) << 32 | u64::from(address[0]), address[1])
    }
    fn say(&mut self, state: u32, head: u32) {
        let ring = (u64::from(self.raw(REPORT_PLACE, 4)) | u64::from(self.raw(REPORT_PLACE + 4, 4)) << 32) as *mut [u32; 2];
        let entry = unsafe { &mut *ring.add(self.report) };
        assert_eq!(entry[1] >> 31, 0, "the report ran over");
        *entry = [state, head | 1 << 31];
        self.report = (self.report + 1) % (self.raw(REPORT_LAST, 2) as usize + 1);
        self.set(EVENTS, 4, EVENT_REPORT);
    }
    fn send(&mut self) {
        let end = self.raw(SEND.put(), 2) as usize;
        while self.tx * 2 != end {
            let (address, control) = self.fetch(SEND, self.tx);
            assert!(control & 1 << 23 != 0, "the frame has no end");
            let length = (control & 0xffff) as usize;
            assert!((60..=1518).contains(&length));
            self.sent.push(unsafe { std::slice::from_raw_parts(address as *const u8, length) }.to_vec());
            self.tx = (self.tx + 1) % 128;
        }
    }
    fn report_sent(&mut self) {
        self.say(self.tx as u32 * 2, 0x68 << 24);
    }
    /// False without a free buffer
    fn arrive(&mut self, data: &[u8], state: u32) -> bool {
        assert!(chip::works(self), "the receiver is off");
        if self.rx * 2 == self.raw(RECEIVE.put(), 2) as usize {
            return false;
        }
        let (address, control) = self.fetch(RECEIVE, self.rx);
        assert!(address % 8 == 0 && control & 0xffff == 1536);
        // What is longer gets cut.
        assert!(self.raw(RX_FIFO, 4) & 1 << 27 != 0);
        let length = data.len().min(self.raw(RX_CUT, 2) as usize * 4 + 8);
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), address as *mut u8, length) };
        self.rx = (self.rx + 1) % 128;
        self.say((data.len() as u32) << 16 | state, 0x60 << 24 | length as u32);
        true
    }
    fn restarted(&mut self) {
        (self.rx, self.tx, self.report) = (0, 0, 0);
    }
}

impl Bus for Model {
    fn read8(&self, at: u32) -> u8 {
        self.get(at, 1) as u8
    }
    fn read16(&self, at: u32) -> u16 {
        self.get(at, 2) as u16
    }
    fn read32(&self, at: u32) -> u32 {
        self.get(at, 4)
    }
    fn write8(&mut self, at: u32, v: u8) {
        self.put(at, 1, v.into())
    }
    fn write16(&mut self, at: u32, v: u16) {
        self.put(at, 2, v.into())
    }
    fn write32(&mut self, at: u32, v: u32) {
        self.put(at, 4, v)
    }
    fn wait_us(&self, us: u64) {
        self.now.set(self.now.get() + us);
    }
}

const GOOD: u32 = chip::RX_GOOD;
const GIGABIT: Link = Link { speed: 1000, full: true };

fn started(mut m: Model) -> (Model, Kind, Rings) {
    let kind = chip::identify(&mut m).unwrap();
    let rings = Rings::new(Area::allocate(rings::PAGES).unwrap(), kind.unsure()).unwrap();
    assert_eq!(chip::start(&mut m, &kind, rings.places()), Ok(MAC));
    rings.open(&mut m);
    chip::listen(&mut m);
    chip::follow(&mut m, Some(GIGABIT));
    (m, kind, rings)
}
fn usual() -> (Model, Kind, Rings) {
    started(Model::new(0xb6, 2, 12, PORT_1111))
}
fn frame(i: usize, length: usize) -> Vec<u8> {
    (0..length).map(|at| (at * 7 + i) as u8).collect()
}

#[test]
fn every_family_starts() {
    for (id, revision, memory, identity, family) in [
        (0xb4, 1, 0, PORT_1149, Family::EcUltra),
        (0xb4, 3, 0, PORT_1149, Family::EcUltra),
        (0xb5, 2, 0, PORT_1149, Family::Extreme),
        (0xb6, 2, 12, PORT_1111, Family::Ec),
        (0xb7, 1, 1, PORT_3082, Family::Fe),
        (0xb8, 0, 0, PORT_3016, Family::FePlus),
        (0xb8, 1, 0, PORT_3016, Family::FePlus),
        (0xb9, 2, 0, PORT_1149, Family::Supreme),
        (0xba, 0, 0, PORT_1149, Family::Ultra2),
        (0xbc, 0, 0, PORT_1149, Family::Optima),
    ] {
        let (mut m, kind, mut rings) = started(Model::new(id, revision, memory, identity));
        assert_eq!((kind.family, kind.revision), (family, revision));
        // Power and connection of the port
        assert_eq!(m.port[0] & 0x0c00, 0, "{family:?}");
        assert_eq!(m.port[22], 0, "{family:?} stays on another page");
        assert_eq!(m.port[9], if kind.slow() { 0 } else { 0x300 }, "{family:?}");
        assert_eq!(m.raw(CONFIG_WRITE, 1), 1, "{family:?}: configuration stays open");
        assert_eq!(m.raw(MASK, 4), EVENT_REPORT);
        assert_eq!(m.raw(CONFIG + 0x40, 4) & 0xf << 26, 0);
        let levels = m.pages.iter().filter(|p| p.0 == 0xff).count();
        assert_eq!(levels, match (family, revision) {
            (Family::EcUltra, _) => 4,
            (Family::Ultra2, _) | (Family::Optima, 0) => 2,
            _ => 0,
        });
        assert_eq!(m.port[29] == 17, kind.unsure());
        assert!(m.now.get() < 200_000, "{family:?} took {} us", m.now.get());
        let mut out = vec![];
        assert!(m.arrive(&frame(1, 64), GOOD));
        rings.receive(&mut m, &mut out);
        assert_eq!(out, [frame(1, 64)]);
        assert!(rings.transmit(&mut m, &frame(2, 100)));
        assert_eq!(m.sent, [frame(2, 100)]);
    }
}

#[test]
fn others_are_refused() {
    for (id, revision) in [(0xb3, 1), (0xb6, 0), (0xbb, 0), (0xbd, 0), (0x0a, 0), (0xff, 0)] {
        let mut m = Model::new(id, revision, 0, PORT_1111);
        assert!(chip::identify(&mut m).is_err(), "{id:#x}");
        assert_eq!(m.resets, 0, "a chip that is not ours was reset");
    }
    let mut m = Model::new(0xb6, 2, 12, PORT_1111);
    m.dead = true;
    assert!(chip::identify(&mut m).is_err());
}

#[test]
fn a_port_without_answer_ends_the_start() {
    let mut m = Model::new(0xb4, 2, 0, PORT_1149);
    m.port_works = false;
    let kind = chip::identify(&mut m).unwrap();
    let rings = Rings::new(Area::allocate(rings::PAGES).unwrap(), false).unwrap();
    assert!(chip::start(&mut m, &kind, rings.places()).is_err());
    assert_eq!(port::link(&mut m, &kind), None);
    chip::stop(&mut m);
    assert!(m.in_reset);
    assert!(m.now.get() < 200_000);
}

#[test]
fn speed_and_duplex_reach_the_mac() {
    let (mut m, kind, _) = usual();
    for (result, link, mode, gap) in [
        (0xac00, Some(GIGABIT), 0x88 | 0x20, 0x1e),
        (0x8c00, Some(Link { speed: 1000, full: false }), 0x88, 0x1e),
        (0x6c00, Some(Link { speed: 100, full: true }), 0x08 | 0x20, 0x18),
        (0x0c00, Some(Link { speed: 10, full: false }), 0, 0x18),
        (0xec00, None, 0, 0),
        (0xa400, None, 0, 0), // Still negotiating
    ] {
        m.port[17] = result;
        assert_eq!(port::link(&mut m, &kind), link, "{result:#x}");
        chip::follow(&mut m, link);
        assert_eq!(chip::works(&m), link.is_some());
        if link.is_some() {
            assert_eq!(m.raw(MODE, 2), 0x1800 | 0x2017 | mode);
            assert_eq!(m.raw(SERIAL_MODE, 2) & 0x1f, gap);
        }
    }
    m.port[17] = 0xac00;
    m.cable = false;
    assert_eq!(port::link(&mut m, &kind), None);
    let (mut slow, kind, _) = started(Model::new(0xb8, 1, 0, PORT_3016));
    slow.port[17] = 0x6c00;
    assert_eq!(port::link(&mut slow, &kind), Some(Link { speed: 100, full: true }));
}

#[test]
fn frames_go_around_the_rings_many_times() {
    let (mut m, _, mut rings) = usual();
    let mut out = vec![];
    for i in 0..5_000 {
        let data = frame(i, 60 + i * 13 % 1459);
        assert!(m.arrive(&data, GOOD), "no buffer for frame {i}");
        assert!(rings.transmit(&mut m, &data));
        assert_eq!(m.sent.pop().unwrap(), data);
        if i % 40 == 39 {
            m.report_sent();
            rings.receive(&mut m, &mut out);
            assert_eq!(rings.oldest(), None);
            for (k, got) in out.drain(..).enumerate() {
                let i = i - 39 + k;
                assert!(got == frame(i, 60 + i * 13 % 1459), "frame {i}");
            }
        }
    }
}

#[test]
fn full_rings_lose_nothing_that_was_accepted() {
    let (mut m, _, mut rings) = usual();
    let accepted = (0..200).take_while(|i| m.arrive(&frame(*i, 80), GOOD)).count();
    assert_eq!(accepted, 127);
    let mut out = vec![];
    rings.receive(&mut m, &mut out);
    assert_eq!(out.len(), 127);
    assert!(m.arrive(&frame(0, 80), GOOD));

    assert_eq!((0..200).take_while(|i| rings.transmit(&mut m, &frame(*i, 80))).count(), 127);
    assert_eq!(rings.oldest(), Some(0));
    m.report_sent();
    rings.receive(&mut m, &mut out);
    assert_eq!(rings.oldest(), None);
    assert!(rings.transmit(&mut m, &[7; 20]));
    let short = m.sent.last().unwrap();
    assert!(short.len() == 60 && short[..20] == [7; 20] && short[20..] == [0; 40]);
    assert!(!rings.transmit(&mut m, &[]) && !rings.transmit(&mut m, &[0; 1519]));
}

#[test]
fn damaged_frames_are_dropped_and_their_buffers_return() {
    let (mut m, _, mut rings) = usual();
    let mut out = vec![];
    for i in 0..300 {
        let (data, state) = match i % 5 {
            0 => (frame(i, 100), GOOD | 1 << 1),
            1 => (frame(i, 100), 0),
            2 => (frame(i, 4000), GOOD), // Cut
            3 => (frame(i, 8), GOOD),
            _ => (frame(i, 1518), GOOD),
        };
        assert!(m.arrive(&data, state), "{i}");
        rings.receive(&mut m, &mut out);
    }
    assert_eq!(out.len(), 60);
    assert!(out.iter().all(|f| f.len() == 1518));
    // The first FE+ reports nonsense for frames that are fine.
    let (mut m, _, mut rings) = started(Model::new(0xb8, 0, 0, PORT_3016));
    m.arrive(&frame(1, 90), 0);
    let entry = rings.places().report.0 as *mut u32;
    unsafe { entry.write_volatile(0x1234_0002) };
    out.clear();
    rings.receive(&mut m, &mut out);
    assert_eq!(out, [frame(1, 90)]);
}

#[test]
fn nonsense_in_the_report_does_no_harm() {
    let (mut m, _, mut rings) = usual();
    let mut out = vec![];
    assert!(rings.transmit(&mut m, &frame(0, 80)));
    m.say(0xfff, 0x68 << 24);
    m.say(90, 0x68 << 24); // Further than anything handed over
    m.say(0, 0x7f << 24);
    rings.receive(&mut m, &mut out);
    assert_eq!((rings.oldest(), out.len()), (Some(0), 0));
    m.report_sent();
    rings.receive(&mut m, &mut out);
    assert_eq!(rings.oldest(), None);
}

#[test]
fn a_restart_begins_with_empty_rings() {
    let (mut m, kind, mut rings) = usual();
    for i in 0..50 {
        m.arrive(&frame(i, 80), GOOD);
        rings.transmit(&mut m, &frame(i, 80));
    }
    m.stuck = true; // Sending does not stop by itself.
    let before = m.now.get();
    chip::stop(&mut m);
    assert!(m.in_reset && m.now.get() - before < 5_000);
    rings.clear();
    m.restarted();
    chip::start(&mut m, &kind, rings.places()).unwrap();
    rings.open(&mut m);
    chip::follow(&mut m, Some(GIGABIT));
    let mut out = vec![];
    rings.receive(&mut m, &mut out);
    assert!(out.is_empty() && rings.oldest().is_none());
    assert!(m.arrive(&frame(3, 70), GOOD));
    rings.receive(&mut m, &mut out);
    assert_eq!(out, [frame(3, 70)]);
}

#[test]
fn a_start_after_one_that_failed_succeeds() {
    let (mut m, kind, mut rings) = usual();
    for works in [false, false, true] {
        m.port_works = works;
        chip::stop(&mut m);
        rings.clear();
        m.restarted();
        assert_eq!(chip::start(&mut m, &kind, rings.places()).is_ok(), works);
        if !works {
            chip::stop(&mut m);
            assert!(m.in_reset);
        }
    }
    rings.open(&mut m);
    chip::follow(&mut m, Some(GIGABIT));
    assert!(m.arrive(&frame(4, 70), GOOD));
    let mut out = vec![];
    rings.receive(&mut m, &mut out);
    assert_eq!(out, [frame(4, 70)]);
}

#[test]
fn a_receiver_that_keeps_its_frames_is_noticed() {
    let (mut m, ..) = usual();
    assert!(chip::may_stall(&m));
    let look = |m: &mut Model, at: u32, level: u32| {
        m.set(RX_FIFO_AT, 4, at);
        m.set(RX_FIFO_LEVEL, 4, level);
        chip::held(m)
    };
    let empty = look(&mut m, 5, 0);
    let some = look(&mut m, 5, 3);
    let more = look(&mut m, 5, 9);
    let moved = look(&mut m, 6, 9);
    assert!(!empty.stuck_since(&empty), "silence is no fault");
    assert!(more.stuck_since(&some) && some.stuck_since(&some));
    assert!(!some.stuck_since(&more) && !moved.stuck_since(&more));
    look(&mut m, 0, 0);
    m.set(RECEIVE.fifo_at(), 1, 4);
    m.set(RECEIVE.fifo_level(), 1, 2);
    let mover = chip::held(&m);
    assert!(mover.stuck_since(&mover));
    assert!(!chip::may_stall(&Model::new(0xb4, 2, 0, PORT_1149)));
}

#[test]
fn an_interrupt_is_held_back_until_it_is_released() {
    let (mut m, _, _rings) = usual();
    assert!(!chip::event(&mut m), "not ours");
    assert!(!m.held_back.get(), "the line of another device stays blocked");
    m.arrive(&frame(0, 80), GOOD);
    assert!(chip::event(&mut m));
    assert!(m.held_back.get());
    assert_eq!(m.raw(EVENTS, 4), 0);
    chip::release(&mut m);
    assert!(!m.held_back.get());
    m.dead = true;
    assert!(!chip::event(&mut m));
}

#[test]
fn a_chip_that_was_pulled_out_is_left_alone() {
    let (mut m, kind, _) = usual();
    m.dead = true;
    let (before, writes) = (m.now.get(), m.order.len());
    chip::stop(&mut m);
    assert_eq!(m.order.len(), writes);
    assert_eq!(port::link(&mut m, &kind), None);
    assert!(chip::gone(&m) && m.now.get() - before < 5_000);
}
