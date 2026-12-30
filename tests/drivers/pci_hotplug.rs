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
    no_power_switch: bool,
    reject_address: bool,
    bridge_reads: Vec<(u8, u8)>,
    package_selected: bool,
    package_checks: usize,
    functions: Vec<Function>,
    writes: Vec<(u8, u8, u32)>,
    waited_ms: u32,
    os_requested: bool,
    refreshed: bool,
    devices: Vec<PciDevice>,
    events: Vec<Event>,
}
thread_local!(static MODEL: RefCell<Model> = RefCell::default());

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {};
}

#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}

#[path = "../../drivers/usb/xhci/handoff.rs"]
mod handoff;
#[path = "../../drivers/usb/xhci/legacy.rs"]
mod legacy;

const XHCI_MMIO_PAGES: usize = 16;
const WINDOW: u32 = 0x8100_0000;

fn rd32(base: u64, offset: u32) -> u32 {
    assert_eq!((base, offset), (u64::from(WINDOW) + 0x400, 0));
    MODEL
        .with_borrow(|m| 1 | legacy::BIOS_OWNED | if m.os_requested { legacy::OS_OWNED } else { 0 })
}
fn wr32(base: u64, offset: u32, value: u32) {
    assert_eq!(value, rd32(base, offset) | legacy::OS_OWNED);
    MODEL.with_borrow_mut(|m| m.os_requested = true);
}
fn settle_ms(ms: u32) {
    MODEL.with_borrow_mut(|m| m.waited_ms += ms);
}

struct Function {
    command: u32,
    bar: u32,
    reads: usize,
    activate_at: usize,
}
impl Function {
    fn access(&mut self, offset: u8, write: Option<u32>) -> u32 {
        match offset {
            0 => 0x1234,
            4 => {
                if let Some(value) = write {
                    self.command = value;
                } else {
                    self.reads += 1;
                    if self.reads == self.activate_at {
                        self.command |= 4;
                    }
                }
                self.command
            }
            0x10 => {
                if let Some(value) = write {
                    self.bar = value & 0xffff_0000;
                }
                self.bar
            }
            _ => 0,
        }
    }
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

        // Bridge 00:0N.0 leads to bus N. Optional functions have a 64 KiB BAR.
        pub fn config_access(
            bus: u8,
            dev: u8,
            function: u8,
            offset: u8,
            width: u8,
            write: Option<u32>,
        ) -> Option<u32> {
            if bus != 0 {
                return Some(MODEL.with_borrow_mut(|m| {
                    if m.functions.is_empty() {
                        return if offset == 0 { 0x1234 } else { 0 };
                    }
                    if let Some(value) = write {
                        m.writes.push((function, offset, value));
                        if m.reject_address && offset == 0x10 && value == crate::WINDOW {
                            return 0;
                        }
                    }
                    if function == 0 && offset == 0x0e && m.functions.len() > 1 {
                        return 0x80;
                    }
                    let Some(f) = m.functions.get_mut(function as usize) else {
                        return if width == 2 { 0xffff } else { u32::MAX };
                    };
                    f.access(offset, write)
                }));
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
                (0x20, _) if !m.functions.is_empty() => 0x8100_8100,
                (0x34, _) => 0x40,
                (0x40, _) => 0x0100_0010,
                (0x54, _) if m.no_power_switch => 0x41,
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
        pub fn pci_config_read32(bus: u8, dev: u8, function: u8, offset: u8) -> u32 {
            if bus == 0 {
                MODEL.with_borrow_mut(|m| m.bridge_reads.push((dev, offset)));
            }
            config_access(bus, dev, function, offset, 4, None).unwrap_or(u32::MAX)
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
                bars: MODEL.with_borrow(|m| {
                    let mut bars = [0; 6];
                    if let Some(f) = m.functions.get(function as usize) {
                        bars[0] = f.bar;
                    }
                    bars
                }),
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
        pub fn plugging() {
            MODEL.with_borrow_mut(|m| {
                m.refreshed = true;
                m.package_checks += 1;
            });
        }
        pub fn claims(_: &PciDevice) -> bool {
            MODEL.with_borrow_mut(|m| {
                assert!(std::mem::take(&mut m.refreshed), "stale package selection");
                m.package_selected
            })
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

        fn insert(commands: &[u32], activate_at: usize) {
            MODEL.set(Default::default());
            bridges(1);
            MODEL.with_borrow_mut(|m| {
                m.status[1] = 0x40;
                m.functions = commands
                    .iter()
                    .enumerate()
                    .map(|(index, &command)| crate::Function {
                        command,
                        bar: 0x8200_0000 + ((index as u32) << 16),
                        reads: 0,
                        activate_at,
                    })
                    .collect();
            });
            super::added(&mut slots()[0]);
        }

        fn blocked_after(expected: &[(u8, u8, u32)]) {
            MODEL.with_borrow(|m| {
                assert_eq!(m.writes, expected);
                assert_eq!(m.package_checks, 0);
                assert!(m.devices.iter().all(|p| p.bus == 0));
            });
            assert_eq!(events(), [Power(1, true)]);
            service(|_, _| panic!("active endpoint reached USB"));
        }

        #[test]
        fn active_master_protects_every_function_before_assignment() {
            for command in [4, 6] {
                insert(&[command], 0);
                blocked_after(&[]);
                insert(&[2, command], 0);
                blocked_after(&[]);
                MODEL.with_borrow(|m| assert!(m.functions[1].reads > 0));
            }
        }

        #[test]
        fn master_activated_after_preflight_blocks_first_write() {
            insert(&[2], 2);
            blocked_after(&[]);
            MODEL.with_borrow(|m| assert_eq!(m.functions[0].command, 6));
        }

        #[test]
        fn master_activated_after_decode_disable_blocks_bar_writes() {
            insert(&[2], 4);
            blocked_after(&[(0, 4, 0)]);
            MODEL.with_borrow(|m| assert_eq!(m.functions[0].command, 4));
        }

        #[test]
        fn rejected_memory_address_cannot_reach_usb_or_packages() {
            bridges(1);
            MODEL.with_borrow_mut(|m| {
                m.reject_address = true;
                m.functions.push(crate::Function {
                    command: 2,
                    bar: 0,
                    reads: 0,
                    activate_at: 0,
                });
            });
            super::added(&mut slots()[0]);
            MODEL.with_borrow(|m| {
                assert!(m.writes.contains(&(0, 0x10, crate::WINDOW)));
                assert_eq!(m.functions[0].command, 0);
                assert_eq!(m.package_checks, 0);
                assert!(m.devices.iter().all(|p| p.bus == 0));
            });
            assert_eq!(events(), [Power(1, true)]);
        }

        #[test]
        fn wide_bar_requires_both_words_before_reserving_windows() {
            use super::{pci_bars, Ports, Ranges};
            let mut memory = Ranges([(0, 0), (0x1_8000_0000, 0x1_8000_1000)]);
            let mut ports = Ports::new(1, 0, 0xc0c0, 0);
            for reject in [Some(0x10), Some(0x14), None] {
                let mut bars = [0; 6];
                let ok = pci_bars::assign(&mut memory, &mut ports, |offset, value| {
                    let i = usize::from(offset - 0x10) / 4;
                    if let Some(v) = value {
                        if Some(offset) != reject || v == u32::MAX {
                            bars[i] = match offset {
                                0x10 => (v & 0xffff_f000) | 0xc,
                                0x14 => v,
                                0x18 => (v & 0xffff_ffe0) | 1,
                                _ => 0,
                            };
                        }
                    }
                    bars[i]
                });
                assert_eq!(ok, reject.is_none(), "rejected word {reject:?}");
                if ok {
                    assert_eq!(&bars[..3], &[0x8000_000c, 1, 0xc001]);
                }
            }
        }

        #[test]
        fn button_release_without_slot_power_requires_idle_reinsertion() {
            for stopped in [false, true] {
                MODEL.set(Default::default());
                bridges(1);
                MODEL.with_borrow_mut(|m| {
                    m.no_power_switch = true;
                    m.status[1] = 0x41; // Present, attention button pressed.
                    m.functions.push(crate::Function {
                        command: 6,
                        bar: crate::WINDOW,
                        reads: 0,
                        activate_at: 0,
                    });
                });
                pci::add(1, 0, 0);
                let mut ports = slots();
                scan(&mut ports);
                assert_eq!(events(), [Request(1, 0, false)]);
                service(|_, inserted| {
                    assert!(!inserted);
                    if stopped {
                        MODEL.with_borrow_mut(|m| m.functions[0].command = 2);
                    }
                    true
                });
                scan(&mut ports);
                assert_eq!(events(), [Removed(1, 0)]);
                // No slot reset. Keeping the card present cannot rebind it.
                scan(&mut ports);
                MODEL.with_borrow_mut(|m| m.status[1] = 0);
                scan(&mut ports);
                assert!(events().is_empty());
                MODEL.with_borrow_mut(|m| m.status[1] = 0x40);
                scan(&mut ports);
                if stopped {
                    assert_eq!(events(), [Request(1, 0, true)]);
                    service(|p, inserted| {
                        assert!(inserted);
                        assert_eq!(p.bars[0], crate::WINDOW);
                        true
                    });
                    scan(&mut ports);
                    assert!(events().is_empty());
                } else {
                    assert!(events().is_empty());
                    MODEL.with_borrow(|m| {
                        assert!(m.writes.is_empty());
                        assert_eq!(m.package_checks, 0);
                    });
                }
            }
        }

        #[test]
        fn inactive_master_reaches_real_firmware_timeout() {
            insert(&[2], 0);
            assert_eq!(events(), [Power(1, true), Request(1, 0, true)]);
            service(|p, inserted| {
                assert!(inserted);
                assert_eq!(p.bars[0], crate::WINDOW);
                assert!(!crate::handoff::take_from_firmware(
                    u64::from(p.bars[0]),
                    0x0100_0000
                ));
                true
            });
            MODEL.with_borrow(|m| {
                assert!(m.os_requested);
                assert_eq!(m.waited_ms, 2000);
            });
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
        fn selected_package_preempts_usb_after_bridge_inventory() {
            bridges(1);
            let mut ports = slots();
            MODEL.with_borrow_mut(|m| {
                m.status[1] = 0x40;
                m.package_selected = true;
            });
            scan(&mut ports);
            MODEL.with_borrow(|m| {
                assert_eq!(m.bridge_reads, [(1, 0x10), (1, 0x14)]);
                assert!(!m.refreshed);
            });
            assert_eq!(events(), [Power(1, true), Fallback(1)]);
            service(|_, _| panic!("selected package also reached USB"));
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
