//! rustc --edition 2021 --test tests/drivers/i219_older.rs
//! The Intel chips of 2006 to 2009 against a model of their registers.
extern crate alloc;
use std::{cell::{Cell, UnsafeCell}, collections::HashMap};
#[path = "../../drivers/network/i219/controller.rs"]
mod controller;
#[path = "../../drivers/network/i219/desktop.rs"]
mod desktop;
#[path = "../../drivers/network/i219/older.rs"]
mod older;
#[path = "../../drivers/network/i219/pch.rs"]
mod pch;
#[path = "../../drivers/network/watch.rs"]
mod watch;
use controller::*;
use pch::*;

struct Ring<D, const COUNT: usize> {
    base: u64,
    descriptors: Vec<UnsafeCell<D>>,
    packets: Vec<Vec<u8>>,
}
impl<D: Default, const COUNT: usize> Ring<D, COUNT> {
    fn new(base: u64) -> Self {
        let descriptors = (0..COUNT).map(|_| UnsafeCell::new(D::default())).collect();
        Self { base, descriptors, packets: vec![vec![0; 2048]; COUNT] }
    }
    fn dma_base(&self) -> u64 {
        self.base
    }
    fn buffer_address(&self, i: usize) -> u64 {
        self.base + 4096 * (1 + i as u64)
    }
    fn descriptor(&self, i: usize) -> *mut D {
        self.descriptors[i].get()
    }
    unsafe fn transmit(&mut self, i: usize, data: &[u8]) {
        self.packets[i][..data.len()].copy_from_slice(data)
    }
    unsafe fn receive(&self, i: usize, len: usize, out: &mut Vec<Vec<u8>>) {
        out.push(self.packets[i][..len].to_vec())
    }
}

const PBA: u32 = 0x1000;
const PBS: u32 = 0x1008;
const PHY_CTRL: u32 = 0xf10;
const IGP: u32 = 0x02a8_0391;
const FAST: u32 = 0x02a8_0330;
const BM: u32 = 0x0141_0cb0;

struct Model {
    family: Family,
    id: u32,
    addr: u32,
    words: HashMap<u32, u32>,
    phy: HashMap<(u16, u32), u16>,
    page: u16,
    kumeran: HashMap<u32, u16>,
    master: bool,
    wait: Cell<u64>,
    chip_resets: Vec<bool>,
    port_resets: u32,
    /// The port and the MAC lose step until the port was reset so often.
    lost: u32,
    /// It does not say when its settings are loaded.
    quiet: bool,
    negotiations: u32,
}
impl Model {
    fn new(family: Family, id: u32, addr: u32) -> Self {
        let mut m = Self {
            family, id, addr,
            words: HashMap::new(), phy: HashMap::new(), page: 0, kumeran: HashMap::new(),
            master: true, wait: Cell::new(0), chip_resets: Vec::new(), port_resets: 0, lost: 0, quiet: false, negotiations: 0,
        };
        m.set(0x5400, 0x4433_2202);
        m.set(0x5404, 0x8000_6655);
        m.set(0x5b54, 1 << 6); // The port may be reset
        m.set(0x10, 1 << 8); // Settings are there
        m.set(PBA, 0x000a_0010);
        m.fresh_port();
        m
    }
    fn set(&mut self, reg: u32, value: u32) {
        self.words.insert(reg, value);
    }
    fn fresh_port(&mut self) {
        self.phy.clear();
        self.phy.insert((0, 2), (self.id >> 16) as u16);
        self.phy.insert((0, 3), self.id as u16);
        self.phy.insert((0, 0), 0x1140);
        self.phy.insert((0, 4), 0x0de1);
        self.phy.insert((0, 9), 0x0300);
        self.phy.insert((0, 16), 2);
    }
    fn port(&self, reg: u32) -> u16 {
        self.phy.get(&(0, reg)).copied().unwrap_or(0)
    }
    fn mdic(&mut self, value: u32) {
        assert_ne!(self.read(EXTCNF) & 32, 0, "the port is not ours");
        let (addr, reg) = (value >> 21 & 31, value >> 16 & 31);
        if addr != self.addr {
            self.set(MDIC, value & !0xffff | 1 << 28 | 1 << 30);
            return;
        }
        let selects = if self.id == BM { 22 } else { 31 };
        let page = if reg > 15 && reg != selects { self.page } else { 0 };
        if value & 1 << 26 != 0 {
            let mut data = value as u16;
            if reg == selects {
                self.page = if self.id == BM { data } else { data >> 5 };
            }
            if reg == 0 {
                self.negotiations += u32::from(data & 0x200 != 0);
                data &= !0x8200;
            }
            assert!(!(self.id == FAST && reg == 9), "this port has no gigabit");
            self.phy.insert((page, reg), data);
        }
        let mut data = self.phy.get(&(page, reg)).copied().unwrap_or(0);
        if (page, reg) == (770, 19) {
            data = if self.port_resets < self.lost { 2 } else { 0 };
        }
        self.set(MDIC, value & !0xffff | 1 << 28 | u32::from(data));
    }
}
impl Bus for Model {
    fn family(&self) -> Family {
        self.family
    }
    fn read(&self, reg: u32) -> u32 {
        assert!(reg < 0x6000);
        self.words.get(&reg).copied().unwrap_or(0)
    }
    fn write(&mut self, reg: u32, value: u32) {
        if matches!(reg, RX | TX | PBA | PBS) {
            assert!(!self.master, "changed during transfers");
        }
        if reg == CTRL && value & 1 << 26 != 0 {
            assert!(!self.master);
            assert_ne!(self.read(EXTCNF) & 32, 0);
            self.chip_resets.push(value & 1 << 31 != 0);
            let keep = [0x5400, 0x5404, 0x5b54, 0x10, PBA, PBS, 0x28, PHY_CTRL];
            self.words.retain(|reg, _| keep.contains(reg));
            if value & 1 << 31 != 0 {
                self.fresh_port();
                // Finished, and the port was reset
                *self.words.get_mut(&0x10).unwrap() |= 1 << 9;
                self.set(STATUS, 1 << 9 | 1 << 10);
            }
            return;
        }
        if reg == CTRL && value & 1 << 31 != 0 && self.read(CTRL) & 1 << 31 == 0 {
            assert_ne!(self.read(EXTCNF) & 32, 0);
            self.port_resets += 1;
            self.fresh_port();
            self.set(0x10, 1 << 8 | u32::from(!self.quiet) << 9);
            self.set(STATUS, self.read(STATUS) | 1 << 9 | 1 << 10);
        }
        if reg == 0x34 {
            assert_ne!(self.read(EXTCNF) & 32, 0);
            let at = value >> 16 & 31;
            if value & 1 << 21 == 0 {
                self.kumeran.insert(at, value as u16);
            }
            self.set(reg, self.kumeran.get(&at).copied().unwrap_or(0).into());
            return;
        }
        self.set(reg, value);
        if reg == MDIC {
            self.mdic(value);
        }
    }
    fn set_bus_master(&mut self, enable: bool) -> bool {
        self.master = enable;
        true
    }
    fn wait_us(&self, us: u64) {
        self.wait.set(self.wait.get() + us)
    }
}
fn setup(m: Model) -> Result<Controller<Model>> {
    let mut nic = Controller::new(m, Queue::new(0x120000), Queue::new(0x220000))?;
    nic.start()?;
    Ok(nic)
}

#[test]
fn every_chip_has_its_name() {
    for (ids, generation, called) in [
        (&[0x1049, 0x104a, 0x104b, 0x104d][..], Family::Ich8, "82566"),
        (&[0x104c, 0x10c4, 0x10c5], Family::Ich8, "82562"),
        (&[0x1501], Family::Ich8, "82567"),
        (&[0x10bd, 0x294c], Family::Ich9, "82566"),
        (&[0x10c0, 0x10c2, 0x10c3], Family::Ich9, "82562"),
        (&[0x10bf, 0x10cb, 0x10e5, 0x10f5], Family::Ich9, "82567"),
        (&[0x10cc, 0x10cd, 0x10ce, 0x10de, 0x10df, 0x1525], Family::Ich10, "82567"),
    ] {
        for &id in ids {
            assert_eq!(family(id), Some(generation), "{id:x}");
            assert!(name(id).unwrap().contains(called), "{id:x}");
        }
    }
}
#[test]
fn each_generation_works_with_each_port() {
    for generation in [Family::Ich8, Family::Ich9, Family::Ich10] {
        for id in [IGP, FAST, BM] {
            for addr in if id == BM { 2..3 } else { 1..3 } {
                let mut nic = setup(Model::new(generation, id, addr)).unwrap();
                let m = &nic.bus;
                assert_eq!(m.chip_resets, [true], "the buffer is divided once");
                let first = generation == Family::Ich8;
                assert_eq!((m.read(PBA), m.read(PBS)), if first { (8, 16) } else { (18, 0) });
                assert_eq!(m.read(0x5b00) & 0x3f, if first { 0x3f } else { 0 });
                assert_eq!(m.read(RFCTL), NFS_DISABLE | if first { 3 << 16 } else { 0 });
                assert_eq!(m.read(TX + 0x40) >> 28 & 3, if first { 3 } else { 0 });
                assert_eq!(m.read(EXT) & (1 << 20 | 1 << 17 | 1 << 22), 1 << 17 | 1 << 22);
                assert_eq!(m.read(STATUS) & (1 << 9 | 1 << 10), 0);
                assert_eq!((m.kumeran[&4], m.kumeran[&9]), (0xffff, 0x3f));
                assert_eq!((m.port(4), m.negotiations), (0x1e1, 1));
                assert_eq!(m.port(9), if id == FAST { 0x300 } else { 0x200 });
                let (reg, value) = match id {
                    IGP => (18, 1 << 12),
                    FAST => (28, 1 << 7),
                    _ => (16, 0x0860),
                };
                assert_eq!(m.port(reg), value);
                assert_eq!(m.read(EXTCNF) & 32, 0);
                assert_eq!(nic.mac, [2, 0x22, 0x33, 0x44, 0x55, 0x66]);
                assert!(m.wait.get() < 300_000);
                nic.bus.set(STATUS, 0x43);
                nic.poll(&mut Vec::new());
                assert!(nic.link() && nic.send(&[1; 64]));
                assert_eq!(nic.bus.read(TIPG) & 0x3ff, 8);
            }
        }
    }
    assert!(setup(Model::new(Family::Ich9, 0x0154_0050, 2)).is_err());
}
#[test]
fn a_link_of_the_firmware_stays_unless_it_is_slow() {
    for (slow, negotiations) in [(0, 0), (2, 1)] {
        let mut m = Model::new(Family::Ich9, BM, 2);
        m.set(PBA, 18);
        m.set(STATUS, 2);
        m.set(PHY_CTRL, slow);
        m.set(EXT, 1 << 11); // A pin of the board
        m.phy.insert((0, 0), 0x1140);
        let nic = setup(m).unwrap();
        assert!(nic.bus.chip_resets.is_empty());
        assert_eq!((nic.bus.negotiations, nic.bus.read(PHY_CTRL)), (negotiations, 0));
    }
}
#[test]
fn the_port_is_not_reset_where_its_settings_would_be_lost() {
    for (generation, reg, value, whole) in [
        (Family::Ich8, 0x5b54, 0, false),
        (Family::Ich8, 0x28, 1 << 27, false),
        (Family::Ich8, 0x28, 1, false),
        (Family::Ich8, 0x10, 0, false),
        (Family::Ich9, 0x28, 1 << 27, true),
        (Family::Ich9, 0x10, 0, false),
        (Family::Ich10, 0x10, 0, true),
    ] {
        let mut m = Model::new(generation, IGP, 1);
        m.set(reg, value);
        assert_eq!(setup(m).unwrap().bus.chip_resets, [whole], "{generation:?} {reg:x}");
    }
}
#[test]
fn a_port_out_of_step_is_reset_or_slowed_down() {
    let linked = |mut m: Model, status| {
        m.set(PBA, 8);
        m.set(PBS, 16);
        let mut nic = setup(m).unwrap();
        let before = nic.bus.negotiations;
        nic.bus.set(STATUS, status);
        nic.bus.wait.set(0);
        nic.poll(&mut Vec::new());
        let m = &nic.bus;
        assert_eq!(m.read(EXTCNF) & 32, 0);
        assert!(m.wait.get() < 250_000, "{}", m.wait.get());
        (m.port_resets, m.read(PHY_CTRL), m.negotiations - before, m.port(18))
    };
    let first = |lost| {
        let mut m = Model::new(Family::Ich8, IGP, 1);
        m.lost = lost;
        m
    };
    assert_eq!(linked(first(0), 0x83), (0, 0, 0, 1 << 12));
    assert_eq!(linked(first(3), 0x83), (3, 0, 1, 1 << 12));
    assert_eq!(linked(first(99), 0x83), (10, 0x48, 1, 1 << 12));
    assert_eq!(linked(first(99), 0x43), (0, 0, 0, 1 << 12), "only at gigabit speed");
    let mut quiet = first(99);
    quiet.quiet = true;
    assert_eq!(linked(quiet, 0x83), (1, 0x48, 1, 1 << 12));
    let mut held = first(99);
    held.set(0x5b54, 0);
    assert_eq!(linked(held, 0x83), (0, 0x48, 1, 1 << 12));
    let mut other = Model::new(Family::Ich9, IGP, 1);
    other.lost = 99;
    assert_eq!(linked(other, 0x83).0, 0);
}
#[test]
fn works_again_after_a_sleep() {
    let mut nic = setup(Model::new(Family::Ich8, IGP, 1)).unwrap();
    nic.pause().unwrap();
    let mut fresh = Model::new(Family::Ich8, IGP, 1);
    fresh.master = false;
    nic.bus = fresh;
    nic.resume().unwrap();
    nic.bus.set(STATUS, nic.bus.read(STATUS) | 0x82);
    assert!(nic.link() && nic.send(&[1; 64]));
    assert_eq!(nic.bus.chip_resets, [true]);
}
