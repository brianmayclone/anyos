// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/ohci_bulk.rs
#[path = "../../drivers/usb/ohci/bulk.rs"]
mod bulk;

const BASE: u32 = 0x0080_c000;
const FLAGS: u32 = 0x0040_0101;
const CARRY: u32 = 2;

#[test]
fn only_the_two_bulk_slots_can_alternate() {
    assert_eq!(bulk::FIRST, 368);
    for offset in 0..4096 {
        let expected = match offset {
            368 => Some((368, 384)),
            384 => Some((384, 368)),
            _ => None,
        };
        assert_eq!(bulk::pair(offset), expected, "offset {offset}");
    }
    assert_eq!(bulk::pair(u32::MAX), None);
}

#[test]
fn idle_endpoint_accepts_only_carry() {
    let tail = BASE + bulk::FIRST;
    for bits in 0..16 {
        assert_eq!(
            bulk::append(tail | bits, tail, FLAGS, FLAGS),
            bits == 0 || bits == CARRY,
            "HeadP bits {bits}"
        );
    }
    assert!(!bulk::append(tail + 16, tail, FLAGS, FLAGS));
    for bit in 0..32 {
        assert!(!bulk::append(tail, tail, FLAGS ^ (1 << bit), FLAGS));
    }
}

#[test]
fn old_head_writeback_hides_a_requeued_fixed_descriptor() {
    // The controller sampled the empty list before software rewrote HeadP.
    let tail = BASE + 304;
    let sampled = tail | CARRY;
    let mut head = BASE + 288;
    assert_ne!(head & !15, tail);
    head = sampled;
    assert_eq!(head & !15, tail);
}

#[test]
fn old_head_writeback_keeps_the_appended_descriptor_visible() {
    let mut tail = BASE + bulk::FIRST;
    for carry in [CARRY, 0, CARRY, 0] {
        let sampled = tail | carry;
        assert!(bulk::append(sampled, tail, FLAGS, FLAGS));
        let (active, dummy) = bulk::pair(tail - BASE).unwrap();
        tail = BASE + dummy;
        // A late write of the sampled head still selects the new transfer.
        let head = sampled;
        assert_eq!(head & !15, BASE + active);
        assert_ne!(head & !15, tail);
        assert!(!bulk::append(head, tail, FLAGS, FLAGS));
    }
}
