// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/pci_hotplug.rs
#![allow(dead_code)]
extern crate alloc;

use drivers::pci::PciDevice;
use std::cell::RefCell;

#[derive(Debug, PartialEq)]
enum Event {
    Request(u8, u8, bool),
    Removed(u8, u8),
    Power(u8, bool),
    Fallback(u8),
}
use Event::*;

#[derive(Default)]
struct Model {
    status: [u32; 4],
    after_pause: Option<u32>,
    acknowledgements: usize,
    disconnected: bool,
    devices: Vec<PciDevice>,
    events: Vec<Event>,
}
thread_local!(static MODEL: RefCell<Model> = RefCell::default());

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {};
}

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(t: T) -> Self {
                Self(std::sync::Mutex::new(t))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn sleep_until(_: u32) {
            crate::MODEL.with_borrow_mut(|m| {
                if let Some(status) = m.after_pause.take() {
                    m.status[1] = status;
                }
            });
        }
        pub fn spawn_worker(_: extern "C" fn(), _: u32, _: &str) {}
    }
}
mod arch {
    pub mod x86 {
        pub mod pit {
            pub const TICK_HZ: u32 = 1000;
            pub fn get_ticks() -> u32 {
                0
            }
        }
    }
}

mod drivers {
    pub mod pci {
        use crate::{Power, Removed, MODEL};

        #[derive(Default, Clone)]
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub header_type: u8,
            pub class_code: u8,
            pub subclass: u8,
            pub prog_if: u8,
            pub bars: [u32; 6],
        }

        // Bridge 00:0N.0 leads to bus N. Endpoints require no BARs.
        pub fn config_access(
            bus: u8,
            dev: u8,
            _: u8,
            offset: u8,
            _: u8,
            write: Option<u32>,
        ) -> Option<u32> {
            if bus != 0 {
                return Some(if offset == 0 { 0x1234 } else { 0 });
            }
            if offset == 0x5a
                && write.is_none()
                && MODEL.with_borrow(|m| m.status[dev as usize] == u32::MAX)
            {
                return None;
            }
            Some(MODEL.with_borrow_mut(|m| match (offset, write) {
                (6, _) => 0x10,
                (0x19, _) => dev.into(),
                (0x34, _) => 0x40,
                (0x40, _) => 0x0100_0010,
                (0x54, _) => 0x42,
                (0x58, Some(v)) => {
                    m.events.push(Power(dev, v & 0x400 == 0));
                    0
                }
                (0x5a, v) => {
                    if v.is_some() {
                        m.acknowledgements += 1;
                    }
                    m.status[dev as usize] &= !v.unwrap_or(0);
                    m.status[dev as usize]
                }
                _ => 0,
            }))
        }
        pub fn devices() -> Vec<PciDevice> {
            MODEL.with_borrow(|m| m.devices.clone())
        }
        pub fn add(bus: u8, device: u8, function: u8) -> Option<PciDevice> {
            let p = PciDevice {
                bus,
                device,
                function,
                class_code: 0x0c,
                subclass: 3,
                prog_if: 0x30,
                ..Default::default()
            };
            MODEL.with_borrow_mut(|m| m.devices.push(p.clone()));
            Some(p)
        }
        pub fn remove(p: &PciDevice) {
            MODEL.with_borrow_mut(|m| {
                m.devices
                    .retain(|d| (d.bus, d.function) != (p.bus, p.function));
                m.events.push(Removed(p.bus, p.function));
            })
        }
        pub fn revalidate(p: &PciDevice) -> Option<PciDevice> {
            if MODEL.with_borrow(|m| m.disconnected) {
                return None;
            }
            devices()
                .into_iter()
                .find(|d| (d.bus, d.function) == (p.bus, p.function))
        }
    }
    pub mod usb {
        pub mod xhci {
            pub mod hotplug {
                use crate::{Event, PciDevice, MODEL};
                mod changes {
                    include!("../../drivers/usb/xhci/hotplug/changes.rs");
                }
                pub(crate) use changes::Request;
                thread_local!(static QUEUE: changes::Changes = changes::Changes::new());

                pub fn change(p: &PciDevice, inserted: bool) -> Option<Request> {
                    let request = QUEUE.with(|q| q.change(p, inserted))?;
                    MODEL.with_borrow_mut(|m| {
                        m.events.push(Event::Request(p.bus, p.function, inserted))
                    });
                    Some(request)
                }
                pub fn service(apply: impl FnOnce(PciDevice, bool) -> bool) {
                    QUEUE.with(|q| q.service(apply));
                }
            }
        }
    }
    pub mod nt {
        use crate::{Fallback, PciDevice, MODEL};
        pub fn claims(_: &PciDevice) -> bool {
            false
        }
        pub fn unplugged(_: &PciDevice) -> bool {
            false
        }
        pub fn plugged(p: &PciDevice) {
            MODEL.with_borrow_mut(|m| m.events.push(Fallback(p.bus)));
        }
    }
    pub mod network {
        pub fn unplug_wired(_: (u8, u8, u8)) {}
    }
    pub mod pci_drivers {
        pub fn probe_exact(_: &crate::PciDevice) -> Option<()> {
            None
        }
    }
    pub mod hal {
        pub fn register_hotplug_pci(_: (), _: crate::PciDevice) {}
        pub fn take_pci_driver(_: &crate::PciDevice) -> Option<Box<()>> {
            None
        }
    }
}

mod hotplug {
    include!("../../drivers/platform/pci_hotplug.rs");

    #[cfg(test)]
    mod tests {
        use super::{pci, scan, slots};
        use crate::drivers::usb::xhci::hotplug::service;
        use crate::{Event, PciDevice, MODEL};
        use Event::*;

        fn bridges(count: u8) {
            MODEL.with_borrow_mut(|m| {
                m.devices = (1..=count)
                    .map(|device| PciDevice {
                        device,
                        header_type: 1,
                        ..Default::default()
                    })
                    .collect()
            });
        }
        fn events() -> Vec<Event> {
            MODEL.with_borrow_mut(|m| std::mem::take(&mut m.events))
        }

        #[test]
        fn empty_after_unknown_boot_status_requires_missing_device() {
            bridges(1);
            pci::add(1, 0, 0);
            MODEL.with_borrow_mut(|m| m.status[1] = 0xffff);
            let mut ports = slots();
            ports.retain_mut(super::prepare);
            MODEL.with_borrow_mut(|m| m.status[1] = 0);
            scan(&mut ports);
            assert!(events().is_empty(), "boot device still answers");
            MODEL.with_borrow_mut(|m| m.disconnected = true);
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
            service(|_, inserted| !inserted);
            MODEL.with_borrow_mut(|m| {
                m.disconnected = false;
                m.status[1] = 0x40;
            });
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Removed(1, 0),
                    Power(1, false),
                    Power(1, true),
                    Request(1, 0, true)
                ]
            );
        }

        #[test]
        fn unknown_boot_status_retries_and_discards_firmware_button() {
            bridges(1);
            pci::add(1, 0, 0);
            MODEL.with_borrow_mut(|m| m.status[1] = 0xffff);
            super::start();
            let mut ports = std::mem::take(&mut *super::SLOTS.lock());
            assert_eq!(ports.len(), 1);
            MODEL.with_borrow_mut(|m| m.status[1] = 0x41);
            scan(&mut ports);
            scan(&mut ports);
            assert!(events().is_empty());
            MODEL.with_borrow_mut(|m| m.status[1] = 0);
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
        }

        #[test]
        fn missing_status_defers_power_but_not_completed_removal() {
            bridges(1);
            pci::add(1, 0, 0);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1] = 0x41);
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
            service(|_, inserted| !inserted);
            MODEL.with_borrow_mut(|m| m.status[1] = 0xffff);
            scan(&mut ports);
            assert_eq!(events(), [Removed(1, 0)]);
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert_eq!(events(), [Power(1, false)]);
        }

        #[test]
        fn unknown_status_cannot_remove_an_active_function() {
            bridges(1);
            pci::add(1, 0, 0);
            let mut ports = slots();
            for status in [0xffff, u32::MAX, 0x40] {
                MODEL.with_borrow_mut(|m| m.status[1] = status);
                scan(&mut ports);
                assert!(events().is_empty());
                assert!(ports[0].present);
            }
            MODEL.with_borrow(|m| assert_eq!(m.acknowledgements, 0));
            MODEL.with_borrow_mut(|m| m.status[1] = 0);
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
        }

        #[test]
        fn failed_access_cannot_insert_or_acknowledge_events() {
            bridges(1);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1] = u32::MAX);
            scan(&mut ports);
            ports[0].forget_events();
            assert!(events().is_empty());
            MODEL.with_borrow(|m| assert_eq!(m.acknowledgements, 0));
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert_eq!(events(), [Power(1, true), Request(1, 0, true)]);
        }

        #[test]
        fn unreadable_second_sample_cannot_cancel_queued_probe() {
            bridges(1);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert_eq!(events(), [Power(1, true), Request(1, 0, true)]);
            MODEL.with_borrow_mut(|m| {
                m.status[1] = 0;
                m.after_pause = Some(0xffff);
            });
            scan(&mut ports);
            let mut started = false;
            service(|_, inserted| {
                started = inserted;
                true
            });
            assert!(started);
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert!(events().is_empty());
        }

        #[test]
        fn delayed_removal_is_local_and_remembers_reinsertion() {
            bridges(2);
            pci::add(1, 0, 0);
            pci::add(1, 0, 1);
            MODEL.with_borrow_mut(|m| {
                m.devices.push(PciDevice {
                    bus: 2,
                    class_code: 2,
                    ..Default::default()
                });
                m.status[1] = 0x41; // occupied, release button pressed
            });
            let mut ports = slots();
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Request(1, 0, false),
                    Request(1, 1, false),
                    Removed(2, 0),
                    Power(2, false)
                ]
            );
            MODEL.with_borrow_mut(|m| m.status[1] = 0);
            scan(&mut ports);
            assert!(events().is_empty());
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            service(|p, inserted| {
                assert!(!inserted);
                assert_eq!(p.function, 0);
                true
            });
            scan(&mut ports);
            assert_eq!(events(), [Removed(1, 0)]);
            service(|_, inserted| !inserted);
            scan(&mut ports);
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Removed(1, 1),
                    Power(1, false),
                    Power(1, true),
                    Request(1, 0, true)
                ]
            );
        }

        #[test]
        fn queued_insertion_skips_identical_replacement() {
            bridges(1);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert_eq!(events(), [Power(1, true), Request(1, 0, true)]);
            MODEL.with_borrow_mut(|m| m.status[1] = 0);
            scan(&mut ports);
            // Same PCI identity, address and BARs before the first dispatch.
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            service(|_, _| panic!("stale insertion reached probe"));
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
            service(|_, inserted| {
                assert!(!inserted);
                false
            });
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Removed(1, 0),
                    Power(1, false),
                    Power(1, true),
                    Request(1, 0, true)
                ]
            );
            let mut probes = 0;
            service(|p, inserted| {
                assert!(inserted);
                assert_eq!((p.bus, p.bars), (1, [0; 6]));
                probes += 1;
                true
            });
            scan(&mut ports);
            assert_eq!(probes, 1);
            assert!(events().is_empty());
        }

        #[test]
        fn replacement_during_probe_does_not_inherit_fallback() {
            bridges(1);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
            scan(&mut ports);
            assert_eq!(events(), [Power(1, true), Request(1, 0, true)]);
            service(|_, inserted| {
                assert!(inserted);
                MODEL.with_borrow_mut(|m| m.status[1] = 0);
                scan(&mut ports);
                assert!(events().is_empty());
                MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
                false
            });
            scan(&mut ports);
            assert_eq!(events(), [Request(1, 0, false)]);
            service(|_, _| false);
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Removed(1, 0),
                    Power(1, false),
                    Power(1, true),
                    Request(1, 0, true)
                ]
            );
        }

        #[test]
        fn failed_probe_falls_back_only_for_unchanged_device() {
            bridges(3);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| m.status[1..].fill(0x40));
            scan(&mut ports);
            assert_eq!(
                events(),
                [
                    Power(1, true),
                    Request(1, 0, true),
                    Power(2, true),
                    Request(2, 0, true),
                    Power(3, true),
                    Request(3, 0, true)
                ]
            );
            MODEL.with_borrow_mut(|m| {
                m.devices.retain(|p| p.bus != 2);
                m.devices.iter_mut().find(|p| p.bus == 3).unwrap().bars[0] = 0x1000;
            });
            for _ in 0..3 {
                service(|_, _| false);
            }
            scan(&mut ports);
            scan(&mut ports);
            assert_eq!(events(), [Fallback(1)]);
        }
    }
}
