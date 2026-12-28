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
    bar_writes: Vec<(u8, u32)>,
    reject_bar: Option<u8>,
    reject_disable: bool,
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
            bar_writes: Vec::new(),
            reject_bar: None,
            reject_disable: false,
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
        if offset == 4 && ((s.reject_decode && value & 2 != 0) || (s.reject_disable && value & 2 == 0)) {
            return true;
        }
        let r = &mut s.regs[offset as usize / 4];
        *r = *r & 0xffff0000 | u32::from(value);
        true
    }
    fn write32(&self, offset: u8, value: u32) -> bool {
        let mut s = self.0.borrow_mut();
        assert_eq!(s.regs[1] & 7, 0, "BAR writes require decoding disabled");
        s.bar_writes.push((offset, value));
        if s.reject_bar != Some(offset) {
            s.regs[offset as usize / 4] = value;
        }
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

const LOQ_ID: u32 = 0x51e88086;
const LOQ_ADDRESS: u64 = 0x1_9000_0000;

fn unassigned_loq() -> Fake {
    let cfg = Fake::new();
    cfg.set(0, LOQ_ID);
    cfg.set(0x10, 4);
    cfg.set(0x14, 0);
    cfg
}

fn assert_unassigned(cfg: &Fake) {
    assert_eq!(cfg.read(4) & 0xffff, 0);
    assert_eq!(cfg.read(0x10), 4);
    assert_eq!(cfg.read(0x14), 0);
}

#[test]
fn restore_firmware_bar_enables_decode_and_rolls_back() {
    let cfg = unassigned_loq();
    let lease = Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).unwrap();
    assert_eq!(cfg.read(4) & 0xffff, 2);
    assert_eq!(cfg.read(0x10), 0x9000_0004);
    assert_eq!(cfg.read(0x14), 1);
    drop(lease);
    assert_unassigned(&cfg);
    assert_eq!(cfg.0.borrow().writes, [(4, 2), (4, 0)]);
}

#[test]
fn restore_low_address_preserves_bar_type() {
    let cfg = unassigned_loq();
    let lease = Lease::restore(cfg.clone(), LOQ_ID, 0xfed0_0000).unwrap();
    assert_eq!(cfg.read(0x10), 0xfed0_0004);
    assert_eq!(cfg.read(0x14), 0);
    drop(lease);
    assert_unassigned(&cfg);
}

#[test]
fn restore_rejects_wrong_identity_or_existing_assignment_or_command() {
    for (offset, value) in [
        (0, ID),
        (0x10, 0x9000_0004),
        (0x10, 0),
        (0x14, 1),
        (4, 0x0010_0001),
        (4, 0x0010_0002),
        (4, 0x0010_0004),
    ] {
        let cfg = unassigned_loq();
        cfg.set(offset, value);
        assert!(Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).is_err());
        assert!(cfg.0.borrow().writes.is_empty());
        assert!(cfg.0.borrow().bar_writes.is_empty());
    }
}

#[test]
fn restore_rejects_invalid_firmware_addresses() {
    for address in [0, 0xff000, 0x100001, 1 << 52, u64::MAX] {
        let cfg = unassigned_loq();
        assert!(Lease::restore(cfg.clone(), LOQ_ID, address).is_err());
        assert!(cfg.0.borrow().writes.is_empty());
        assert!(cfg.0.borrow().bar_writes.is_empty());
    }
}

#[test]
fn restore_rolls_back_if_either_bar_dword_fails_readback() {
    for offset in [0x10, 0x14] {
        let cfg = unassigned_loq();
        cfg.0.borrow_mut().reject_bar = Some(offset);
        assert!(Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).is_err());
        assert_unassigned(&cfg);
        assert!(cfg.0.borrow().writes.iter().all(|&(offset, value)| offset != 4 || value & 2 == 0));
    }
}

#[test]
fn restore_rolls_back_after_decode_failure() {
    let cfg = unassigned_loq();
    cfg.0.borrow_mut().reject_decode = true;
    assert!(Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).is_err());
    assert_unassigned(&cfg);
}

#[test]
fn restore_d3_wake_rollback_preserves_power_and_bar() {
    let cfg = unassigned_loq();
    cfg.set(0x44, 0x10b);
    let lease = Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).unwrap();
    assert_eq!(cfg.read(0x44) & 3, 0);
    drop(lease);
    assert_unassigned(&cfg);
    assert_eq!(cfg.read(0x44), 0x10b);
    assert_eq!(cfg.0.borrow().writes, [(0x44, 0x108), (4, 2), (4, 0), (0x44, 0x10b)]);
}

#[test]
fn unassigned_function_may_lose_its_state_on_wake() {
    let cfg = unassigned_loq();
    cfg.set(0x44, 3);
    let lease = Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).unwrap();
    assert_eq!(cfg.read(0x44) & 3, 0);
    assert_eq!(cfg.read(4) & 2, 2);
    drop(lease);
    assert_unassigned(&cfg);
}

#[test]
fn restore_drop_preserves_live_bar_when_decode_cannot_be_disabled() {
    let cfg = unassigned_loq();
    let lease = Lease::restore(cfg.clone(), LOQ_ID, LOQ_ADDRESS).unwrap();
    cfg.0.borrow_mut().reject_disable = true;
    drop(lease);
    assert_eq!(cfg.read(4) & 0xffff, 2);
    assert_eq!(cfg.read(0x10), 0x9000_0004);
    assert_eq!(cfg.read(0x14), 1);
    assert_eq!(cfg.0.borrow().bar_writes.len(), 2);
}

#[path = "../../kernel/src/drivers/input/i2c_hid/window.rs"]
mod window;

#[test]
fn chosen_address_lies_below_everything_in_use() {
    // Graphics, bridges and controllers of a notebook with 48 GiB
    let used = [0x60_0000_0000u64, 0x40_0000_0000, 0x60_1a00_0000, 0x5200_0000, 0xc000_0000, 0x5000_0000];
    let found = window::candidates(used.iter().copied(), 0x4c80_0001, 0xc_b380_0001);
    assert_eq!(found[1..], [Some(0x3f_fff0_0000), Some(0x4ff0_0000)]);
}

#[test]
fn next_to_the_other_registers_comes_first() {
    // A graphics card fills the start of both ranges that the firmware
    // allows, 0x50000000-0xbfffffff and 0x4000000000-0x7fffffffff. The last
    // page of each bridge window counts as in use, too.
    let used = [0x42_0210_0000u64, 0x42_0212_0000, 0x5148_0000, 0x42_0213_4000, 0x42_0213_c000,
        0x42_0213_a000, 0x42_0213_0000, 0xfe01_0000, 0x5000_0000, 0x510f_f000, 0x40_0000_0000,
        0x42_01ff_f000, 0xc000_0000];
    let found = window::candidates(used.iter().copied(), 0x5000_0001, 0x4_b000_0001);
    assert_eq!(found, [Some(0x42_0220_0000), Some(0x3f_fff0_0000), None]);
    // The size of the last one is unknown, but not above its alignment.
    let found = window::candidates([0x40_0000_0000u64, 0x60_1000_0000].into_iter(), 0x5000_0000, 0x4_b000_0000);
    assert_eq!(found[0], Some(0x60_2000_0000));
    // Nothing fits above a register range that may reach the end.
    let found = window::candidates([0x40_0000_0000u64].into_iter(), 0x5000_0000, 0x4_b000_0000);
    assert_eq!(found[0], None);
}

#[test]
fn no_address_without_room() {
    // Registers start right at the end of memory, and nothing lies above
    let used = [0x4c80_0000u64];
    assert_eq!(window::candidates(used.iter().copied(), 0x4c80_0000, 0x40_0010_0000 + (1 << 30))[2], None);
    let found = window::candidates(used.iter().copied(), 0x4c80_0000, 0);
    assert_eq!(found, [None, Some(0x40_3ff0_0000), None]);
    // Unreadable host bridge
    assert_eq!(window::candidates([].into_iter(), 0, 0)[2], None);
}
