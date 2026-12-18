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
