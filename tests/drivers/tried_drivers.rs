//! What System Update remembers of a driver that did not run, and what its page
//! says about the device afterwards.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../system/compositor/settings/src/page_update/protocol.rs"]
mod protocol;
#[path = "../../bin/sysupdate/src/tried.rs"]
mod tried;

const CARD: [u16; 2] = [0x10de, 0x1cb6];

#[test]
fn the_list_keeps_the_reason() {
    let list = tried::add("", "0.7.2", false, CARD, "32.0.15.7391", tried::STOPPED);
    assert_eq!(tried::reason(&list, "0.7.2", CARD, "32.0.15.7391"), Some("stopped"));
    // Another version, device or anyOS may work.
    assert_eq!(tried::reason(&list, "0.7.2", CARD, "32.0.15.739"), None);
    assert_eq!(tried::reason(&list, "0.7.2", [0x10de, 1], "32.0.15.7391"), None);
    assert_eq!(tried::reason(&list, "0.7.3", CARD, "32.0.15.7391"), None);
}
#[test]
fn lines_without_a_reason_still_count() {
    let list = "0.7.2 10DE:1CB6 1.2\n* 8086:2723 22.1\n0.7.2 10DE:1CB7 -\n";
    assert_eq!(tried::reason(list, "0.7.2", CARD, "1.2"), Some(""));
    assert_eq!(tried::reason(list, "0.7.9", [0x8086, 0x2723], "22.1"), Some(""));
    assert_eq!(tried::reason(list, "0.7.2", [0x10de, 0x1cb7], ""), Some(""));
}
#[test]
fn a_new_anyos_forgets_all_but_wifi() {
    let old = "0.7.2 10DE:1CB6 1.2 stopped\n* 8086:2723 22.1\n";
    let list = tried::add(old, "0.7.3", false, CARD, "1.3", "kind");
    assert_eq!(list, "* 8086:2723 22.1\n0.7.3 10DE:1CB6 1.3 kind\n");
    assert!(tried::add(&list, "0.7.3", true, CARD, "1.4", "").ends_with("\n* 10DE:1CB6 1.4\n"));
}
#[test]
fn a_failed_driver_stays_on_the_page() {
    use protocol::{because, Driver, Drivers, Outcome};
    let mut d = Drivers::default();
    d.push(b"DRIVER PAST 01:00.0 10DE:1CB6 030000 32.0.15.7391 stopped\nDRIVER PAST 00:1f.3 8086:51C8 040100 - kind\nDRIVER PAST 00:05.0 8086:0001 040100 1 -\nDRIVER END\n");
    assert!(d.complete && d.offers.is_empty(), "offered again");
    let of = |n: usize| (d.past[n].1, because(d.past[n].1, Some(&d.past[n].2)));
    assert_eq!(of(0), (Outcome::Reverted, Some("Does not run with anyOS yet.")));
    assert_eq!(of(1), (Outcome::Nothing, Some("anyOS cannot use it yet.")));
    assert_eq!(of(2), (Outcome::Nothing, None));
    assert_eq!((d.past[0].0.place(), d.past[0].0.class), (Some([1, 0, 0]), [3, 0, 0]));
    for bad in ["DRIVER PAST 01:00.0 10DE:1CB6 030000 1", "DRIVER PAST 01:00 10DE:1CB6 030000 1 kind", "DRIVER PAST 01:00.0 10DE:1CB6 030000 1 kind more"] {
        assert!(Driver::past(bad).is_none(), "{bad}");
    }
}
