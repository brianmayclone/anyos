// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/xhci_dma_stop.rs
use std::cell::RefCell;

#[derive(Default)]
struct Model {
    before: bool,
    after: bool,
    command: u32,
    writes: usize,
    express: Option<u8>,
    status: u16,
}

thread_local!(static MODEL: RefCell<Model> = RefCell::default());

mod drivers {
    pub mod pci {
        use crate::MODEL;
        #[derive(Clone, Copy)]
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
        }
        pub fn revalidate(p: &PciDevice) -> Option<PciDevice> {
            MODEL.with_borrow(|m| {
                let matches = if m.writes == 0 { m.before } else { m.after };
                matches.then_some(*p)
            })
        }
        pub fn capability(_: &PciDevice, id: u8) -> Option<u8> {
            assert_eq!(id, 0x10);
            MODEL.with_borrow(|m| {
                assert_eq!(m.writes, 1);
                m.express
            })
        }
        pub fn pci_config_read16(bus: u8, dev: u8, function: u8, offset: u8) -> u16 {
            assert_eq!((bus, dev, function, offset), (3, 5, 1, 0x8a));
            MODEL.with_borrow(|m| m.status)
        }
        pub fn pci_config_read32(bus: u8, dev: u8, function: u8, offset: u8) -> u32 {
            assert_eq!((bus, dev, function, offset), (3, 5, 1, 4));
            MODEL.with_borrow(|m| {
                assert_eq!(m.writes, 1);
                m.command
            })
        }
    }
    pub mod usb {
        pub fn cut_off(bdf: [u8; 3]) {
            assert_eq!(bdf, [3, 5, 1]);
            crate::MODEL.with_borrow_mut(|m| m.writes += 1);
        }
    }
}

#[path = "../../drivers/usb/xhci/hotplug/dma.rs"]
mod dma;

fn check(before: bool, command: u32, after: bool, quiet: bool) {
    check_status(before, command, after, Some(0x80), 0, quiet);
}

fn check_status(
    before: bool,
    command: u32,
    after: bool,
    express: Option<u8>,
    status: u16,
    quiet: bool,
) {
    MODEL.with_borrow_mut(|m| {
        *m = Model {
            express,
            status,
            before,
            after,
            command,
            writes: 0,
        }
    });
    let device = drivers::pci::PciDevice {
        bus: 3,
        device: 5,
        function: 1,
    };
    assert_eq!(dma::stop_dma(&device), quiet);
    MODEL.with_borrow(|m| assert_eq!(m.writes, usize::from(before)));
}

#[test]
fn missing_identity_prevents_write_and_release() {
    check(false, 0, true, false);
}

#[test]
fn identity_loss_after_write_prevents_release() {
    check(true, 0x403, false, false);
    check(true, u32::MAX, false, false);
}

#[test]
fn retained_bus_master_or_failed_read_prevents_release() {
    check(true, 0x407, true, false);
    check(true, u32::MAX, true, false);
}

#[test]
fn same_function_with_bus_master_clear() {
    check(true, 0x0010_0403, true, true);
}

#[test]
fn pending_or_unreadable_transactions_keep_memory() {
    check_status(true, 0x403, true, Some(0x80), 0x20, false);
    check_status(true, 0x403, true, Some(0x80), 0xffff, false);
    check_status(true, 0x403, true, Some(0x80), 0x10, true);
}

#[test]
fn missing_or_truncated_express_capability_is_not_confirmation() {
    check_status(true, 0x403, true, None, 0, false);
    check_status(true, 0x403, true, Some(0xfc), 0, false);
}

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {};
}

const DEVICE: drivers::pci::PciDevice = drivers::pci::PciDevice {
    bus: 3,
    device: 5,
    function: 1,
};

// Stand in for a controller owning DMA pages. Record the number of PCI
// shutdown writes seen by the destructor, including a premature drop.
struct Pages<'a>(&'a std::cell::Cell<Option<usize>>);

impl Drop for Pages<'_> {
    fn drop(&mut self) {
        self.0.set(Some(MODEL.with_borrow(|m| m.writes)));
    }
}

#[test]
fn failed_start_releases_pages_only_after_confirmed_stop() {
    for (before, after, status, expected) in [
        (true, true, 0, Some(1)),
        (true, true, 0x20, None),
        (true, false, 0, None),
        (false, true, 0, None),
    ] {
        MODEL.with_borrow_mut(|m| {
            *m = Model {
                before,
                after,
                status,
                express: Some(0x80),
                ..Model::default()
            }
        });
        let dropped = std::cell::Cell::new(None);
        let error = dma::start(&DEVICE, Pages(&dropped), |_| false).err();
        let reason = if expected.is_some() {
            dma::StartError::Retry
        } else {
            dma::StartError::Unconfirmed
        };
        assert_eq!(error, Some(reason));
        assert_eq!(dropped.get(), expected);
        MODEL.with_borrow(|m| assert_eq!(m.writes, usize::from(before)));
    }
}

#[test]
fn successful_start_transfers_ownership_without_stopping_dma() {
    MODEL.with_borrow_mut(|m| {
        *m = Model {
            before: true,
            ..Model::default()
        }
    });
    let dropped = std::cell::Cell::new(None);
    let active = dma::start(&DEVICE, Pages(&dropped), |_| true).unwrap();
    assert_eq!(dropped.get(), None);
    drop(active);
    assert_eq!(dropped.get(), Some(0));
}
