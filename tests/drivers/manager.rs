//! Run only inside the private guest created by manager.py.
#![no_std]
#![no_main]
use anyos_std::{println, process, sys};
#[path = "../../apps/devicemanager/src/drivers.rs"]
mod drivers;
#[path = "../../apps/devicemanager/src/model.rs"]
mod model;
fn t(en: &'static str, _: &'static str) -> &'static str {
    en
}
anyos_std::entry!(main);

fn main() {
    let list = sys::pci_devices().unwrap();
    let test: alloc::vec::Vec<_> = list
        .iter()
        .filter(|p| (p.vendor, p.product) == (0x1b36, 5))
        .collect();
    assert_eq!(test.len(), 2);
    let p = test[0];
    let hw = model::Hardware::Pci {
        location: [p.bus, p.device, p.function],
        id: [p.vendor, p.product],
        class: p.class,
    };
    match process::args(&mut [0; 64]) {
        "install" => {
            assert!(test.iter().all(|p| p.driver.is_empty()));
            let wrong = drivers::Bundle::load("/Unapproved.ddv", hw).unwrap();
            assert!(wrong.apply(hw, false).is_err());
            assert!(!drivers::installed(hw));
            let bundle = drivers::Bundle::load("/Identity.ddv", hw).unwrap();
            bundle.apply(hw, false).unwrap();
            assert!(drivers::installed(hw));
            assert!(bundle.apply(hw, false).is_err());
        }
        "remove" => {
            assert!(test.iter().all(|p| !p.driver.is_empty()));
            let current = drivers::Bundle::load(&drivers::path(hw).unwrap(), hw).unwrap();
            current.apply(hw, true).unwrap();
            assert!(!drivers::installed(hw));
        }
        "verify" => {
            assert!(test.iter().all(|p| p.driver.is_empty()));
            assert!(!drivers::installed(hw));
        }
        _ => panic!(),
    }
    println!("MANAGED_DRIVER_OK");
}
