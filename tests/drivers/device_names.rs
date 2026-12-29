//! What Settings and Device Manager say about the devices of a notebook.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod sys {
    #[derive(Default)]
    pub struct PciDeviceInfo {
        pub bus: u8,
        pub device: u8,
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
        (device(0x10de, 0x1d34, [3, 2, 0], 2), "NVIDIA Quadro P520", Some(Gap::SwitchedOff)),
        (device(0x8086, 0x02ed, [0x0c, 3, 0x30], 1), "Intel USB 3 controller (xHCI)", None),
        (device(0x8086, 0x02b8, [6, 4, 0], 0), "Intel PCI bridge", None),
    ] {
        assert_eq!((name(&d).as_str(), gap(&d)), (wanted, why));
    }
    assert!(!binding(&device(0x8086, 0x1911, [8, 0x80, 0], 2)).problem());
}

#[test]
fn real_gaps_stay_visible() {
    assert_eq!(gap(&device(0x1234, 1, [2, 0, 0], 2)), Some(Gap::Unsupported));
    assert_eq!(gap(&device(0x1234, 1, [2, 0, 0], 3)), Some(Gap::Failed));
    // An NVIDIA card that the driver does not know either
    assert_eq!(gap(&device(0x10de, 1, [3, 0, 0], 2)), Some(Gap::Unsupported));
    assert!(binding(&device(0x8086, 0x15bf, [8, 0x80, 0], 2)).problem());
}
