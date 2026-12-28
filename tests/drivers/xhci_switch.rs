// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_switch.rs
#[path = "../../drivers/usb/xhci/switch.rs"]
mod switch;
use std::cell::RefCell;
use switch::*;

/// A board with nine USB 2 and four USB 3 sockets that can be switched. Bits
/// the board does not allow must never be set.
fn board(usb2: u32, usb3: u32) -> (bool, [u32; 4], Vec<u8>) {
    let space = RefCell::new([usb2, 0x1ff, usb3, 0xf]);
    let order = RefCell::new(Vec::new());
    let changed = take(
        |at| space.borrow()[(at as usize - 0xd0) / 4],
        |at, v| {
            order.borrow_mut().push(at);
            space.borrow_mut()[(at as usize - 0xd0) / 4] = v;
        },
    );
    (changed, space.into_inner(), order.into_inner())
}

#[test]
fn only_the_allowed_sockets_change_and_usb_3_comes_first() {
    assert_eq!(board(0, 0), (true, [0x1ff, 0x1ff, 0xf, 0xf], vec![0xd8, 0xd0]));
    // After waking the registers are empty again, otherwise nothing is written.
    assert_eq!(board(0x1ff, 0xf), (false, [0x1ff, 0x1ff, 0xf, 0xf], vec![]));
    // What the firmware switched beyond the mask stays.
    assert_eq!(board(0x3000, 0xf), (true, [0x31ff, 0x1ff, 0xf, 0xf], vec![0xd0]));
}

#[test]
fn a_controller_that_is_gone_is_left_alone() {
    assert!(!take(|_| u32::MAX, |_, _| panic!("written")));
}

#[test]
fn only_chipsets_with_both_controllers() {
    let ehci = (0x8086, [0x0c, 3, 0x20]);
    let xhci = (0x8086, [0x0c, 3, 0x30]);
    let card = (0x1106, [0x0c, 3, 0x20]);
    assert!(shared(0x8086, None, [xhci, ehci].into_iter()));
    assert!(shared(0x8086, Some([0x17aa, 0x2210]), [ehci, xhci].into_iter()));
    // A newer chipset, also with an old card, and an xHCI card in an old one
    assert!(!shared(0x8086, None, [xhci, card].into_iter()));
    assert!(!shared(0x1b21, None, [ehci, xhci].into_iter()));
    assert!(!shared(0x8086, Some([0x104d, 0x90a8]), [xhci, ehci].into_iter()));
}
