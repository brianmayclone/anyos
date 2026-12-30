// SPDX-License-Identifier: MIT
//! Synthetic bridge registers and I/O BAR sizing responses.

#[path = "../../drivers/platform/pci_ports.rs"]
mod pci_ports;
#[allow(dead_code)]
#[path = "../../drivers/network/rtl8139cp/layout.rs"]
mod layout;

use pci_ports::Ports;

const PCNET: u32 = 0xffff_ffe1; // 32 ports
const RTL8139CP: u32 = 0xffff_ff01; // 256 ports

#[test]
fn network_bars_are_aligned_and_do_not_overlap() {
    let mut ports = Ports::new(1, 0, 0xc0c0, 0);
    let pcnet = ports.take(PCNET).unwrap();
    assert_eq!(pcnet, 0xc000);
    assert_eq!(pcnet & 31, 0);
    let realtek = ports.take(RTL8139CP).unwrap();
    assert_eq!(realtek, 0xc100);
    let bar = u32::from(realtek) | 1;
    assert_eq!(layout::io_base(0x10ec, 0x8139, 0x20, bar), Some(realtek));
    assert_eq!(ports.take(PCNET), Some(0xc200));
}

#[test]
fn only_enabled_non_isa_windows_are_usable() {
    for (command, control, window, upper) in [
        (0, 0, 0xc0c0, 0),
        (6, 0, 0xc0c0, 0), // Memory and bus mastering alone
        (1, 4, 0xc0c0, 0), // ISA forwarding
        (1, 0, 0x0000, 0), // Legacy ports
        (1, 0, 0xc0d0, 0), // Base above limit
        (1, 0, 0xc1c0, 0), // Mixed widths
        (1, 0, 0xc0c1, 0),
        (1, 0, 0xc2c2, 0), // Reserved width
        (1, 0, 0xc1c1, 0x0001_0001), // Entirely above 64 KiB
        (1, 0, 0xc1c1, 0x0001_0000), // Crosses 64 KiB
        (1, 0, 0xc1c1, 0x0000_0001), // Upper base above upper limit
    ] {
        let mut ports = Ports::new(command, control, window, upper);
        assert_eq!(ports.take(PCNET), None, "{command:x}/{control:x}/{window:x}/{upper:x}");
    }
}

#[test]
fn both_widths_include_the_last_bank_without_wrapping() {
    for window in [0xf0f0, 0xf1f1] {
        let mut ports = Ports::new(7, 0, window, 0);
        for bank in 0..16 {
            assert_eq!(ports.take(RTL8139CP), Some(0xf000 + bank * 256));
        }
        assert_eq!(ports.take(PCNET), None);
        assert_eq!(ports.take(RTL8139CP), None);
    }
}

#[test]
fn rejected_masks_do_not_consume_space() {
    let mut ports = Ports::new(1, 0, 0xd1c1, 0);
    for mask in [0, 1, u32::MAX, 0xffff_ffe0, 0xffff_ffe3, 0xffff_ffa1, 0xffff_0001] {
        assert_eq!(ports.take(mask), None, "mask {mask:#x}");
    }
    assert_eq!(ports.take(0xffff_f001), Some(0xc000));
    assert_eq!(ports.take(0xffff_f001), Some(0xd000));
    assert_eq!(ports.take(PCNET), None);
}

#[test]
fn occupied_windows_are_skipped_and_reusable_after_removal() {
    let slot = || Ports::new(1, 0, 0xd0c0, 0);
    for used in [0x8001, 0xc001, 0xdf01] {
        let mut occupied = slot();
        occupied.exclude(&[0x80000000, used]);
        assert_eq!(occupied.take(PCNET), None);
    }
    let mut free = slot();
    // A 64-bit MMIO high word and adjacent windows do not reserve ports.
    free.exclude(&[0xb001, 4, 0xc001, 0xe001]);
    assert_eq!(free.take(PCNET), Some(0xc000));
    assert_eq!(slot().take(PCNET), Some(0xc000));
}

#[test]
fn port_readback_is_required_before_binding() {
    let mut ports = Ports::new(1, 0, 0xc1c1, 0);
    let mut bar = PCNET;
    assert!(ports.assign(PCNET, &mut None, |write| {
        if let Some(value) = write { bar = (value & PCNET) | 1; }
        bar
    }));
    assert_eq!(bar, 0xc001);
    let mut writes = vec![];
    assert!(!ports.assign(RTL8139CP, &mut None, |write| {
        writes.extend(write);
        1
    }));
    assert_eq!(writes, [0xc101, 0]);
    let mut disabled = Ports::new(0, 0, 0xc1c1, 0);
    assert!(disabled.assign(PCNET, &mut None, |write| {
        assert!(write.is_none() || write == Some(0));
        1
    }));
}

#[test]
fn short_masks_and_read_only_bars() {
    let mut ports = Ports::new(1, 0, 0xc0c0, 0);
    assert_eq!(ports.take(0xffe1), Some(0xc000));
    assert_eq!(ports.take(0xff01), Some(0xc100));
    let mut disabled = Ports::new(0, 0, 0xc0c0, 0);
    assert!(!disabled.assign(PCNET, &mut None, |_| 0xc001));
}

#[test]
fn a_function_cannot_enable_partially_assigned_ports() {
    for first in [0xffff_f001, 0xffff_e001] {
        let mut ports = Ports::new(1, 0, 0xc0c0, 0);
        let mut assigned = None;
        let mut bar = 1;
        let mut register = |write: Option<u32>| {
            if let Some(value) = write { bar = value | 1; }
            bar
        };
        assert!(ports.assign(first, &mut assigned, &mut register));
        assert!(!ports.assign(PCNET, &mut assigned, &mut register));
    }
}

#[test]
fn bridge_inventory_uses_the_two_live_registers() {
    for index in [0x10, 0x14] {
        let mut ports = Ports::new(1, 0, 0xc0c0, 0);
        ports.inventory(0x81, &[0; 6], |offset| {
            assert!(matches!(offset, 0x10 | 0x14));
            if offset == index { 0xc101 } else { 0 }
        });
        assert_eq!(ports.take(PCNET), None);
    }
    let mut ports = Ports::new(1, 0, 0xc0c0, 0);
    ports.inventory(0x80, &[0, 0, 0, 0, 0, 0xc001], |_| unreachable!());
    assert_eq!(ports.take(PCNET), None);
}

extern crate alloc;
#[path = "../../drivers/platform/pci_bars.rs"]
mod pci_bars;

#[test]
fn rejected_functions_leave_both_windows_for_the_next_device() {
    let mut memory = pci_bars::Ranges([(0x80000000, 0x80001000), (0, 0)]);
    let mut io = Ports::new(1, 0, 0xc0c0, 0);
    let mut bars = [0; 6];
    let mut probe = |masks: [u32; 6]| {
        bars.fill(0);
        let ok = pci_bars::assign(&mut memory, &mut io, |offset, write| {
            let i = usize::from(offset - 0x10) / 4;
            if let Some(value) = write {
                bars[i] = (value & masks[i]) | (masks[i] & 1);
            }
            bars[i]
        });
        (ok, bars)
    };
    let page = 0xffff_f000;
    // The port window fills before the second BAR.
    assert!(!probe([page | 1, PCNET, 0, 0, 0, 0]).0);
    // Both cursors have advanced when the second memory BAR fails.
    assert!(!probe([RTL8139CP, page, page, 0, 0, 0]).0);
    assert_eq!(probe([PCNET, page, 0, 0, 0, 0]), (true, [0xc001, 0x80000000, 0, 0, 0, 0]));
    assert_eq!(probe([RTL8139CP, 0, 0, 0, 0, 0]), (true, [0xc101, 0, 0, 0, 0, 0]));
}
