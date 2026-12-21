//! Exercise the real LAN95xx initialization without a USB controller.
//! rustc --edition 2021 --test tests/drivers/smsc95xx.rs
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

#[path = "../../drivers/usb/cdc_ecm/smsc95xx.rs"]
mod controller;
#[path = "../../drivers/usb/cdc_ecm/smsc95xx_frame.rs"]
mod frame;

mod arch {
    pub mod hal {
        pub fn delay_ms(_: u32) {}
    }
}

enum UsbSpeed {
    Full,
    High,
    Low,
}

struct Bus {
    speed: UsbSpeed,
    regs: RefCell<BTreeMap<u16, u32>>,
    reads: Cell<usize>,
    writes: Cell<usize>,
    stuck_reset: bool,
    phy: Option<RefCell<[u16; 32]>>,
}

impl Bus {
    fn new() -> Self {
        Self {
            speed: UsbSpeed::High,
            regs: RefCell::new(BTreeMap::from([
                (0, 0xec00_0001),
                (0x14, 0),
                (0x108, 2),
                (0x104, 0),
                (0x114, 0),
            ])),
            reads: Cell::new(0),
            writes: Cell::new(0),
            stuck_reset: false,
            phy: None,
        }
    }
    fn control(&self, req: u8, value: u16, index: u16, data: &mut [u8]) -> Option<()> {
        assert_eq!((req, value), (0xa1, 0));
        self.reads.set(self.reads.get() + 1);
        assert!(self.reads.get() < 500);
        data.copy_from_slice(&self.regs.borrow().get(&index)?.to_le_bytes());
        Some(())
    }
    fn write(&self, req: u8, value: u16, index: u16, data: &[u8]) -> Option<()> {
        assert_eq!((req, value), (0xa0, 0));
        self.writes.set(self.writes.get() + 1);
        let mut word = u32::from_le_bytes(data.try_into().unwrap());
        if index == 0x14 && word & 8 != 0 {
            self.regs.borrow_mut().insert(0x108, 0);
            self.regs.borrow_mut().insert(0x104, 0);
        }
        if index == 0x14 && !self.stuck_reset {
            word &= !8
        }
        if index == 0x114 {
            if let Some(phy) = &self.phy {
                assert_eq!(word >> 11, 1);
                assert_eq!(word & 1, 1);
                let n = ((word >> 6) & 31) as usize;
                let mut phy = phy.borrow_mut();
                if word & 2 != 0 {
                    phy[n] = self.regs.borrow()[&0x118] as u16;
                } else {
                    self.regs.borrow_mut().insert(0x118, phy[n] as u32);
                    if n == 0 {
                        phy[0] &= !0x8000;
                    }
                }
            }
            word &= !1
        }
        self.regs.borrow_mut().insert(index, word);
        Some(())
    }
}

#[test]
fn no_writes_to_other_silicon_external_phy_or_invalid_mac() {
    for (reg, value) in [(0, 0x97300000), (0x14, 4), (0x108, 1), (0x108, 0)] {
        let bus = Bus::new();
        bus.regs.borrow_mut().insert(reg, value);
        assert_eq!(bus.start_lan95xx(), None);
        assert_eq!(bus.writes.get(), 0);
    }
    let mut bus = Bus::new();
    bus.speed = UsbSpeed::Low;
    assert_eq!(bus.start_lan95xx(), None);
    assert_eq!(bus.reads.get(), 0);
}

#[test]
fn mac_timeout_stops_before_phy() {
    let mut bus = Bus::new();
    bus.stuck_reset = true;
    assert_eq!(bus.start_lan95xx(), None);
    assert_eq!(bus.writes.get(), 1);
    assert!(bus.reads.get() <= 105);
}

#[test]
fn stuck_mdio_blocks_no_following_transactions() {
    let bus = Bus::new();
    bus.regs.borrow_mut().insert(0x114, 1);
    assert_eq!(bus.lan95xx_link(0), None);
    assert_eq!(bus.reads.get(), 10);
    assert_eq!(bus.writes.get(), 0);
    bus.regs.borrow_mut().remove(&0x114);
    assert_eq!(bus.lan95xx_link(0), None);
    assert_eq!(bus.reads.get(), 11);
}

#[test]
fn phy_timeout_never_enables_traffic() {
    for (speed, cap) in [(UsbSpeed::Full, 64), (UsbSpeed::High, 8)] {
        let mut bus = Bus::new();
        bus.speed = speed;
        assert_eq!(bus.start_lan95xx(), None);
        let regs = bus.regs.borrow();
        assert_eq!(regs[&0x38], cap);
        assert_eq!(regs[&0x100], 0);
        assert!(!regs.contains_key(&0x10));
    }
}

#[test]
fn supported_chips_full_and_high_speed() {
    for id in [0x9500, 0x9e00, 0xec00] {
        for (speed, burst) in [(UsbSpeed::Full, 64), (UsbSpeed::High, 8)] {
            let mut bus = Bus::new();
            bus.speed = speed;
            bus.regs.borrow_mut().insert(0, id << 16);
            bus.regs.borrow_mut().insert(0x108, 0x44332202);
            bus.regs.borrow_mut().insert(0x104, 0x6655);
            bus.phy = Some(RefCell::new([0; 32]));
            let phy = bus.phy.as_ref().unwrap();
            assert_eq!(bus.start_lan95xx(), Some([2, 34, 51, 68, 85, 102]));
            {
                let r = bus.regs.borrow();
                assert_eq!(r[&0x108], 0x44332202);
                assert_eq!(r[&0x104], 0x6655);
                assert_eq!(r[&0x38], burst);
                assert_eq!(r[&0x14], 0x1422);
                assert_eq!(r[&0x10], 4);
            }
            assert_eq!(phy.borrow()[4], 0x1e1);
            assert_eq!(phy.borrow()[0], 0x1200);
            assert_eq!(bus.lan95xx_link(0), Some(0));
            phy.borrow_mut()[1] = 0x24;
            let mut old = 0;
            for (adv, media, mac) in [
                (0x1e1, 0x100, 0x18000c),
                (0xe1, 0x80, 0x88000c),
                (0x61, 0x40, 0x18000c),
                (0x21, 0x20, 0x88000c),
            ] {
                phy.borrow_mut()[5] = adv;
                assert_eq!(bus.lan95xx_link(old), Some(media));
                assert_eq!(bus.regs.borrow()[&0x100], mac);
                old = media;
            }
            phy.borrow_mut()[1] = 0;
            assert_eq!(bus.lan95xx_link(old), Some(0));
            assert_eq!(bus.regs.borrow()[&0x100], 0);
        }
    }
}
