//! What the developer signs for a driver of a visit.
//! rustc --edition 2021 --test tests/drivers/permit.rs -o /tmp/permit && /tmp/permit
extern crate alloc;
#[path = "../../drivers/module/permit.rs"]
mod permit;
use permit::*;

const SERVICES: &str = include_str!("../../kernel/src/drivers/module/services.rs");

fn example() -> Permit {
    Permit { visit: [7; 16], kernel: "0123abcd".into(), name: "card-reader".into(), at: (2, 31, 7), vendor: 0x10ec, device: 0x525a, sum: [9; 32] }
}

#[test]
fn there_is_one_text_for_each_permission() {
    let text = example().text();
    assert!(text.len() <= MOST);
    assert_eq!(Permit::parse(text.as_bytes()), Some(example()));
    for other in [text.replace("525a", "525A"), format!("{text}\n"), text.trim_end().into(), text.replace('\n', "\r\n"),
                  text.replace("v1", "v2"), text.replace("card-reader", "card reader"), text.replace("card-reader", ""),
                  text.replace("0909", "+909"), text.replace("device 02", "device +2")] {
        assert_eq!(Permit::parse(other.as_bytes()), None, "{other:?}");
    }
}

#[test]
fn dangerous_devices_stay_closed() {
    for (class, subclass, what) in [(1, 6, "disks"), (1, 8, "NVMe"), (3, 0, "displays"), (6, 1, "bridges"), (0x0c, 3, "USB"),
                                    (0x0c, 5, "SMBus"), (5, 0, "memory"), (8, 0, "interrupt controllers"), (0x0b, 0, "processors"),
                                    (0x0c, 0x80, "flash of the firmware"), (7, 0x80, "management engine")] {
        assert!(!device_class(class, subclass), "{what}");
    }
    for (class, subclass, what) in [(2, 0x80, "Wi-Fi"), (2, 0, "Ethernet"), (0xff, 0, "card readers"), (8, 5, "SD hosts"), (0x0d, 0x11, "Bluetooth"),
                                    (4, 3, "sound"), (0x11, 0x80, "sensors")] {
        assert!(device_class(class, subclass), "{what}");
    }
}

#[test]
fn every_service_exists_and_none_reaches_files_or_the_screen() {
    let list = SERVICES.split_once("\nexports! {").unwrap().1.split_once('}').unwrap().0;
    let all: Vec<&str> = list.split_whitespace().collect();
    assert_eq!(all.iter().filter(|name| service(name)).count(), 35);
    for name in all.iter().filter(|n| ["file", "acpi", "light", "display", "screen", "user", "device_", "fd_", "process", "memory", "area"].iter().any(|w| n.contains(w))) {
        assert!(!service(name), "{name}");
    }
}
