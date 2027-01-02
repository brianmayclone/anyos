//! What Settings and Device Manager say about the devices of a notebook.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod sys {
    #[derive(Default)]
    pub struct PciDeviceInfo {
        pub bus: u8,
        pub device: u8,
        pub function: u8,
        pub vendor: u16,
        pub product: u16,
        pub class: [u8; 3],
        pub subsystem: Option<[u16; 2]>,
        pub binding: u8,
        pub driver: String,
    }
}
fn t(en: &'static str, _: &'static str) -> &'static str {
    en
}
#[path = "../../libs/libdevices/src/model.rs"]
mod model;
#[path = "../../libs/libdevices/src/names.rs"]
mod names;
#[path = "../../libs/libdevices/src/nvidia.rs"]
mod nvidia;
#[path = "../../libs/libdevices/src/products.rs"]
mod products;
use products::{binding, gap, name, Gap};

fn device(vendor: u16, product: u16, class: [u8; 3], state: u8) -> sys::PciDeviceInfo {
    sys::PciDeviceInfo { vendor, product, class, binding: state, ..Default::default() }
}

#[test]
fn a_thinkpad_p15s_names_its_devices() {
    // 0 needs no driver, 1 has one, 2 has none
    for (d, wanted, why) in [
        (device(0x8086, 0x1911, [8, 0x80, 0], 2), "Intel GNA", Some(Gap::NotUsed)),
        (device(0x8086, 0x02ef, [5, 0, 0], 0), "Intel PCH Shared SRAM", Some(Gap::NotNeeded)),
        (device(0x8086, 0x15bf, [8, 0x80, 0], 2), "Intel JHL6240 Thunderbolt 3", Some(Gap::Thunderbolt)),
        (device(0x10de, 0x1d34, [3, 2, 0], 2), "NVIDIA Quadro P520", Some(Gap::InventoryOnly)),
        (device(0x8086, 0x02ed, [0x0c, 3, 0x30], 1), "Intel USB 3 controller (xHCI)", None),
        (device(0x8086, 0x02b8, [6, 4, 0], 0), "Intel PCI bridge", None),
    ] {
        assert_eq!((name(&d).as_str(), gap(&d)), (wanted, why));
    }
    assert!(!binding(&device(0x8086, 0x1911, [8, 0x80, 0], 2)).problem());
}

/// System Update has a line for it before any package tells a name.
#[test]
fn a_device_without_a_driver_has_a_name_at_once() {
    for (d, wanted) in [
        (sys::PciDeviceInfo { subsystem: Some([0x8086, 0x0070]), ..device(0x8086, 0x02f0, [2, 0x80, 0], 2) }, "Intel Wi-Fi 6 AX201"),
        (device(0x10ec, 0xb852, [2, 0x80, 0], 2), "Realtek Wi-Fi 6 RTL8852BE"),
        (device(0x10ec, 0x1234, [2, 0x80, 0], 2), "Realtek wireless network adapter"),
        (device(0x10de, 1, [3, 0, 0], 2), "NVIDIA graphics card"),
        // The number stands in the line below.
        (device(0xfff0, 0x1234, [2, 0x80, 0], 2), "Wireless network adapter"),
    ] {
        assert_eq!(products::spoken(&d), wanted);
    }
}

#[test]
fn a_radio_report_belongs_to_one_place() {
    // Three modules with the same PCI ID, reported in another order
    let card = |bus, device, function| sys::PciDeviceInfo {
        bus, device, function, ..self::device(0x8086, 0x51f0, [2, 0x80, 0], 2)
    };
    let radios = [([4, 0, 0], 9560), ([0, 20, 3], 201), ([4, 0, 1], 211)];
    let model = |p: &sys::PciDeviceInfo| products::at(p, radios.into_iter());
    assert_eq!(model(&card(0, 20, 3)), Some(201));
    assert_eq!(model(&card(4, 0, 0)), Some(9560));
    assert_eq!(model(&card(4, 0, 1)), Some(211));
    // Its radio was declined: still an Intel adapter, but nobody else's report
    assert_eq!(model(&card(0, 20, 0)), None);
    assert!(products::intel_wifi(&card(0, 20, 0)));
    assert!(!products::intel_wifi(&device(0x8086, 0x2526, [2, 0x80, 0], 2)));
}

#[test]
fn real_gaps_stay_visible() {
    assert_eq!(gap(&device(0x10de, 0x1d34, [3, 0, 0], 2)), Some(Gap::InventoryOnly));
    assert_eq!(gap(&device(0x10de, 0x1d34, [3, 2, 0], 3)), Some(Gap::Failed));
    assert_eq!(gap(&device(0x10de, 0x1d34, [2, 0, 0], 2)), Some(Gap::Unsupported));
    assert_eq!(gap(&device(0x10de, 0x139a, [3, 0, 0], 2)), Some(Gap::SwitchedOff));
    assert_eq!(gap(&device(0x1234, 1, [2, 0, 0], 2)), Some(Gap::Unsupported));
    assert_eq!(gap(&device(0x1234, 1, [2, 0, 0], 3)), Some(Gap::Failed));
    // An NVIDIA card that the driver does not know either
    assert_eq!(gap(&device(0x10de, 1, [3, 0, 0], 2)), Some(Gap::Unsupported));
    assert!(binding(&device(0x8086, 0x15bf, [8, 0x80, 0], 2)).problem());
}

#[path = "../../libs/stdlib/src/pci_roles.rs"]
pub mod pci_roles;

#[test]
fn windows_offers_follow_the_device_role() {
    use pci_roles::windows_update;
    for id in [0x1911, 0xa74f, 0x15bf] {
        assert!(!windows_update(0x8086, id, [8, 0x80, 0]));
        assert!(windows_update(0x8086, id, [3, 0, 0]));
        assert!(windows_update(0x1002, id, [8, 0x80, 0]));
    }
    assert!(windows_update(0x8086, 0x02e0, [7, 0x80, 0]));
    assert!(windows_update(0x8086, 0x02f0, [2, 0x80, 0]));
    assert!(windows_update(0x10de, 0x1d34, [3, 2, 0]));
    assert!(windows_update(0x8086, 0x02f9, [8, 0x80, 0]));
}
