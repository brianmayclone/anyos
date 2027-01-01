// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_ports.rs
#[path = "../../drivers/usb/xhci/port_range.rs"]
mod port_range;
use port_range::reserve;

#[test]
fn existing_root_numbers_survive_removal_and_replacement() {
    let mut hosts = vec![(0, 8), (8, 16), (24, 32), (56, 32), (88, 32), (120, 8)];
    assert_eq!(reserve(hosts.iter().copied(), 1), None);
    hosts.swap_remove(1);
    assert_eq!(reserve(hosts.iter().copied(), 17), None);
    assert_eq!(reserve(hosts.iter().copied(), 16), Some(8));
    hosts.push((8, 16));
    assert_eq!(reserve(hosts.iter().copied(), 1), None);
    hosts.swap_remove(0);
    assert_eq!(reserve(hosts.iter().copied(), 8), Some(0));
}

#[test]
fn last_root_is_128_and_never_uses_a_hub_address() {
    for count in 1..=32 {
        let used = [(0, 32), (32, 32), (64, 32), (96, 32 - count)];
        assert_eq!(reserve(used.into_iter(), count), Some(128 - count));
        assert_eq!(reserve(used.into_iter(), count + 1), None);
    }
    assert_eq!(reserve([].into_iter(), 0), None);
    assert_eq!(reserve([].into_iter(), 33), None);
}
