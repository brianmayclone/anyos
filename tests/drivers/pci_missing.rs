//! Tests the production missing-driver advisory selection independently of
//! the hardware PCI scan and HAL registry.
extern crate alloc;

mod drivers {
    pub mod pci {
        #[derive(Clone)]
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub vendor_id: u16,
            pub device_id: u16,
            pub class_code: u8,
            pub subclass: u8,
            pub prog_if: u8,
            pub revision_id: u8,
        }
    }
}

#[path = "../../kernel/src/drivers/kdrv/missing.rs"]
mod missing;
use drivers::pci::PciDevice;

fn controller(bus: u8, device: u8, function: u8) -> PciDevice {
    PciDevice {
        bus,
        device,
        function,
        vendor_id: 0x8086,
        device_id: 0x51e8,
        class_code: 0x0c,
        subclass: 0x80,
        prog_if: 0,
        revision_id: 1,
    }
}

#[test]
fn deferred_binding_and_unbinding_update_advisory() {
    let device = controller(0, 21, 0);
    let devices = [device.clone()];
    let key = [0x86, 0x80, 0xe8, 0x51, 0x0c, 0x80, 0, 1];
    let mut bound = Vec::new();
    assert_eq!(missing::records(&devices, &bound, |_| false), [key]);
    bound.push(device);
    assert!(missing::records(&devices, &bound, |_| false).is_empty());
    bound.clear();
    assert_eq!(missing::records(&devices, &bound, |_| false), [key]);
}

#[test]
fn deduplication_follows_per_function_ownership() {
    let a = controller(0, 21, 0);
    let b = controller(0, 21, 1);
    let devices = [a.clone(), b.clone()];
    let key = [0x86, 0x80, 0xe8, 0x51, 0x0c, 0x80, 0, 1];
    assert_eq!(missing::records(&devices, &[], |_| false), [key]);
    assert_eq!(missing::records(&devices, &[a.clone()], |_| false), [key]);
    assert!(missing::records(&devices, &[a, b], |_| false).is_empty());
}

#[test]
fn ignore_bridges_native_matches_and_stale_bindings() {
    let device = controller(0, 21, 0);
    let mut bridge = controller(0, 20, 0);
    bridge.class_code = 0x06;
    let mut native = controller(0, 25, 0);
    native.device_id = 0x51c5;
    let mut stale = device.clone();
    stale.device_id = 0x1234;
    let key = [0x86, 0x80, 0xe8, 0x51, 0x0c, 0x80, 0, 1];
    assert_eq!(
        missing::records(&[device, bridge, native], &[stale], |dev| dev.device_id == 0x51c5),
        [key]
    );
}
