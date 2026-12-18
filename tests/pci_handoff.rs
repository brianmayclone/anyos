//! rustc --edition 2021 --test tests/pci_handoff.rs
#[path = "../kernel/src/boot_info/pci.rs"]
mod receipt;
use receipt::{Function, Inventory};

fn device(id: u16, cmd: u32, flushed: bool) -> Function {
    Function::sample(id, flushed, |off| match off {
        0 => Some(0x11111234),
        4 => Some(cmd),
        8 => Some(if id == 8 { 0x03000001 } else { 0x04030001 }),
        12 => Some(0),
        _ => None,
    })
    .unwrap()
}
fn table(cmd: u32, flushed: bool) -> Inventory {
    let mut list = Inventory::new(8);
    list.push(device(9, cmd, flushed)).unwrap();
    list.push(device(8, 0, true)).unwrap();
    list
}
#[test]
fn rejects_partial_or_changed_inventory() {
    let mut t = table(0, true);
    let same = |id| Ok(device(id, 0, false));
    assert_ne!(receipt::TAG, 0xd1);
    assert!(t.compare(8, 2, same).is_err());
    assert!(t.push(device(9, 0, true)).is_err());
    t.seal();
    assert!(t.push(device(1, 0, true)).is_err());
    assert!(t.compare(8, 2, same).unwrap().drained());
    assert!(t.compare(9, 2, same).is_err());
    assert!(t.compare(8, 1, same).is_err());
    assert!(t.compare(8, 200, same).is_err());
    assert!(t
        .compare(8, 2, |id| {
            let mut f = device(id, 0, false);
            f.class_rev ^= 1;
            Ok(f)
        })
        .is_err());
    assert!(t.compare(8, 2, |id| Ok(device(id + 1, 0, false))).is_err());
    // Simulate RAM corruption in the third DWORD of the first device.
    unsafe {
        let byte = (&mut t as *mut Inventory as *mut u8).add(16);
        *byte ^= 1;
    }
    assert!(t.compare(8, 2, same).is_err());
}
#[test]
fn firmware_flush_and_both_dma_samples_required() {
    for (before, flushed, after) in [(0, false, 0), (4, true, 0), (0, true, 4), (4, true, 4)] {
        let mut t = table(before, flushed);
        t.seal();
        let s = t.compare(8, 2, |id| Ok(device(id, after, false))).unwrap();
        assert_eq!(s.armed_before, (before != 0) as usize);
        assert_eq!(s.armed_after, 2 * (after != 0) as usize);
        assert_eq!(s.flush_failed, (!flushed) as usize);
        assert!(!s.drained());
    }
}
#[test]
fn pending_transactions_and_cycles_are_not_idle() {
    let cap = |header: u32| {
        Function::sample(9, true, |off| match off {
            0 => Some(0x11111234),
            4 => Some(1 << 20),
            8 => Some(0x04030001),
            12 => Some(0),
            0x34 => Some(0x40),
            0x40 => Some(header),
            0x48 => Some(1 << 21),
            _ => None,
        })
    };
    let mut t = Inventory::new(8);
    t.push(device(8, 0, true)).unwrap();
    t.push(cap(0x20010).unwrap()).unwrap();
    t.seal();
    assert!(!t
        .compare(8, 2, |id| Ok(device(id, 0, false)))
        .unwrap()
        .drained());
    assert!(cap(0x24010).is_err());
    assert!(cap(0x20110).is_err());
    assert!(cap(0).is_ok());
}
#[test]
fn capacity_is_bounded_by_boot_page() {
    assert!(core::mem::size_of::<Inventory>() + receipt::OFFSET <= 4096);
    let mut t = Inventory::new(8);
    for id in 0..192 {
        t.push(device(id, 0, true)).unwrap();
    }
    assert!(t.push(device(192, 0, true)).is_err());
}

mod boot_info {
    pub mod pci {
        pub use crate::receipt::Function;
    }
}
#[path = "../kernel/src/arch/x86/amdvi/stop.rs"]
mod stop;

use std::{cell::Cell, rc::Rc};

struct Mock {
    expected: Function,
    live: u32,
    pci: Rc<Cell<u16>>,
    stopped: bool,
    busy: bool,
    reject: bool,
    count: Cell<u8>,
}
impl Mock {
    fn new(id: u16) -> Self {
        let expected = device(id, 7, false);
        Self {
            expected,
            live: expected.id,
            pci: Rc::new(Cell::new(0x407)),
            stopped: false,
            busy: false,
            reject: false,
            count: Cell::new(0),
        }
    }
}

impl stop::Owner for Mock {
    fn identity(&self) -> Function {
        self.expected
    }
    fn read(&self, off: u8) -> Option<u32> {
        Some(match off {
            0 => self.live,
            4 => 0x10_0000 | u32::from(self.pci.get()),
            8 => self.expected.class_rev,
            12 => u32::from(self.expected.header) << 16,
            0x34 => 0x40,
            0x40 => 0x20010,
            0x48 if self.pci.get() & 4 == 0 && self.count.get() != 0 => {
                self.count.set(self.count.get() - 1);
                1 << 21
            }
            0x48 => 0,
            _ => return None,
        })
    }
    fn stop(&mut self) -> Result<(), &'static str> {
        self.stopped = true;
        Ok(())
    }
    fn quiet(&self) -> bool {
        self.stopped && !self.busy
    }
    fn command(&mut self, value: u16) {
        assert!(self.stopped);
        assert_eq!(value, 0x403);
        if !self.reject {
            self.pci.set(value);
        }
    }
}

#[test]
fn no_stop_on_stale_or_unrelated_owner() {
    for peer in [8, 9, 16] {
        let mut group = [Mock::new(8), Mock::new(peer)];
        if peer == 9 {
            group[1].live ^= 0x10000;
        }
        assert!(unsafe { stop::group(&mut group, || true) }.is_err());
        assert!(group.iter().all(|d| !d.stopped && d.pci.get() == 0x407));
    }
}

#[test]
fn no_master_changes_before_every_engine_stops() {
    let mut group = [Mock::new(8), Mock::new(9)];
    group[1].busy = true;
    assert!(unsafe { stop::group(&mut group, || true) }.is_err());
    assert!(group.iter().all(|d| d.stopped && d.pci.get() == 0x407));
}

#[test]
fn failed_readback_or_timeout_never_rearms_stopped_endpoints() {
    for reject in [false, true] {
        let mut group = [Mock::new(8), Mock::new(9)];
        group[1].reject = reject;
        group[1].count.set(3);
        assert!(unsafe { stop::group(&mut group, || true) }.is_err());
        assert_eq!(group[0].pci.get(), 0x403);
        assert_eq!(group[1].pci.get(), if reject { 0x407 } else { 0x403 });
    }
}

#[test]
fn waits_for_pending_and_rechecks_after_handoff() {
    let mut group = [Mock::new(8), Mock::new(9)];
    group[0].count.set(2);
    let command = group[1].pci.clone();
    let mut polls = 0;
    let stopped = unsafe {
        stop::group(&mut group, || {
            polls += 1;
            polls > 3
        })
    }
    .unwrap();
    assert_eq!(polls, 2);
    assert!(stopped.verify().is_ok());
    command.set(0x407);
    assert_eq!(stopped.verify(), Err("DMA requester rearmed"));
    command.set(0x403);
    drop(stopped);
    assert!(group.iter().all(|d| d.stopped && d.pci.get() == 0x403));
}
