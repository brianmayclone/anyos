//! Host exercise of LPSS PCI ownership and rollback.
#[path = "../../kernel/src/drivers/input/i2c_hid/lpss.rs"]
mod lpss;
use lpss::{checked_bar, AccessError, Config, Lease};
use std::{cell::RefCell, rc::Rc};

const ID: u32 = 0x7a4c8086;
const BARS: [u32; 6] = [0x90000004, 1, 0, 0, 0, 0];

#[derive(Clone)]
struct Fake(Rc<RefCell<State>>);
struct State {
    regs: [u32; 64],
    writes: Vec<(u8, u16)>,
    reject_decode: bool,
    relocate: bool,
}
impl Fake {
    fn new() -> Self {
        let mut regs = [0; 64];
        regs[0] = ID;
        regs[1] = 0x00100000;
        regs[4] = BARS[0];
        regs[5] = BARS[1];
        regs[0x34 / 4] = 0x40;
        regs[0x40 / 4] = 1;
        Self(Rc::new(RefCell::new(State {
            regs,
            writes: Vec::new(),
            reject_decode: false,
            relocate: false,
        })))
    }
    fn set(&self, offset: u8, value: u32) {
        self.0.borrow_mut().regs[offset as usize / 4] = value;
    }
}
impl Config for Fake {
    fn read(&self, offset: u8) -> u32 {
        self.0.borrow().regs[offset as usize / 4]
    }
    fn write16(&self, offset: u8, value: u16) -> bool {
        let mut s = self.0.borrow_mut();
        s.writes.push((offset, value));
        if offset == 4 && s.reject_decode && value & 2 != 0 {
            return true;
        }
        let r = &mut s.regs[offset as usize / 4];
        *r = *r & 0xffff0000 | u32::from(value);
        true
    }
    fn wait_ms(&self, _: u32) {
        if self.0.borrow().relocate {
            self.set(0x10, 0);
        }
    }
}

#[test]
fn decode_is_enabled_and_restored() {
    let cfg = Fake::new();
    assert_eq!(checked_bar(&cfg, ID, &BARS), Ok(0x190000000));
    let lease = Lease::acquire(cfg.clone(), ID, &BARS).unwrap();
    assert_eq!(cfg.read(4), 0x00100002);
    drop(lease);
    assert_eq!(cfg.read(4), 0x00100000);
    assert_eq!(cfg.0.borrow().writes, [(4, 2), (4, 0)]);
}

#[test]
fn d3_only_enables_decode_after_d0() {
    let cfg = Fake::new();
    cfg.set(0x44, 0x810b);
    let lease = Lease::acquire(cfg.clone(), ID, &BARS).unwrap();
    drop(lease);
    assert_eq!(
        cfg.0.borrow().writes,
        [(0x44, 0x108), (4, 2), (4, 0), (0x44, 0x10b)]
    );
}

#[test]
fn decode_readback_failure_restores_power() {
    let cfg = Fake::new();
    cfg.set(0x44, 11);
    cfg.0.borrow_mut().reject_decode = true;
    assert!(matches!(
        Lease::acquire(cfg.clone(), ID, &BARS),
        Err(AccessError::Decode)
    ));
    assert_eq!(cfg.read(4) & 0xffff, 0);
    assert_eq!(cfg.read(0x44) & 3, 3);
}

#[test]
fn changed_bar_rejected_before_decode() {
    let cfg = Fake::new();
    cfg.set(0x44, 11);
    cfg.0.borrow_mut().relocate = true;
    assert!(matches!(
        Lease::acquire(cfg.clone(), ID, &BARS),
        Err(AccessError::Bar)
    ));
    assert_eq!(cfg.0.borrow().writes, [(0x44, 8), (0x44, 11)]);
}

#[test]
fn never_enable_memory_with_bus_mastering() {
    let cfg = Fake::new();
    cfg.set(4, 0x00100004);
    assert!(matches!(
        Lease::acquire(cfg.clone(), ID, &BARS),
        Err(AccessError::Command)
    ));
    assert!(cfg.0.borrow().writes.is_empty());
}

#[test]
fn already_enabled_d0_needs_no_writes() {
    let cfg = Fake::new();
    cfg.set(4, 0x00100002);
    drop(Lease::acquire(cfg.clone(), ID, &BARS).unwrap());
    assert!(cfg.0.borrow().writes.is_empty());
}

#[test]
fn malformed_caps_fail_without_writes() {
    let cfg = Fake::new();
    cfg.set(0x40, 0x4005);
    assert!(matches!(
        Lease::acquire(cfg.clone(), ID, &BARS),
        Err(AccessError::Capability)
    ));
    assert!(cfg.0.borrow().writes.is_empty());
}

#[test]
fn d3_reset_required_leaves_device_untouched() {
    let cfg = Fake::new();
    cfg.set(0x44, 3);
    assert!(matches!(
        Lease::acquire(cfg.clone(), ID, &BARS),
        Err(AccessError::ResetRequired)
    ));
    assert!(cfg.0.borrow().writes.is_empty());
}
