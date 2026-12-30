// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/xhci_handoff.rs
#![allow(dead_code)]
use std::cell::RefCell;

#[path = "../../drivers/usb/xhci/access.rs"]
mod access;
#[path = "../../drivers/usb/xhci/hotplug/apply.rs"]
mod dispatch;
#[path = "../../drivers/usb/xhci/recover/fresh.rs"]
mod fresh;
type ResultHC<T> = Result<T, &'static str>;
#[derive(Debug)]
enum StartError {
    Retry,
}
#[path = "../../drivers/usb/xhci/handoff.rs"]
mod handoff;
#[path = "../../drivers/usb/xhci/init.rs"]
mod init;
#[path = "../../drivers/usb/xhci/legacy.rs"]
mod legacy;
#[path = "../../drivers/usb/xhci/port_range.rs"]
mod port_range;
use access::Access;
use handoff::take_from_firmware;

#[macro_export]
macro_rules! serial_println { ($($arg:tt)*) => { let _ = format_args!($($arg)*); }; }
pub use serial_println as serial_verbose_println;

const BASE: u64 = 0x10000;
const LEGACY: u64 = BASE + 0x400;
const XHCI_MMIO_PAGES: usize = 16;
const CAP_CAPLENGTH: u32 = 0;
const CAP_HCSPARAMS1: u32 = 4;
const CAP_HCSPARAMS2: u32 = 8;
const CAP_HCCPARAMS1: u32 = 0x10;
const CAP_DBOFF: u32 = 0x14;
const CAP_RTSOFF: u32 = 0x18;
const CTX_SIZE_NORMAL: usize = 32;
const CTX_SIZE_LARGE: usize = 64;

#[derive(Clone)]
struct PciDevice {
    bus: u8,
    device: u8,
    function: u8,
    interrupt_line: u8,
    bars: [u32; 6],
}
const PCI: PciDevice = PciDevice {
    bus: 1,
    device: 0,
    function: 0,
    interrupt_line: 4,
    bars: [BASE as u32, 0, 0, 0, 0, 0],
};

#[derive(Default)]
struct Model {
    release: bool,
    reject_os: bool,
    support: u32,
    command: u32,
    waited: u32,
    events: Vec<&'static str>,
}
thread_local!(static MODEL: RefCell<Model> = RefCell::default());

fn pci_config_read32(_: u8, _: u8, _: u8, offset: u8) -> u32 {
    assert_eq!(offset, 4);
    MODEL.with_borrow(|m| m.command)
}
fn pci_config_write32(_: u8, _: u8, _: u8, offset: u8, value: u32) {
    assert_eq!(offset, 4);
    MODEL.with_borrow_mut(|m| {
        if m.support & legacy::BIOS_OWNED != 0 {
            assert_ne!(value & 4, 0, "disabled firmware bus mastering");
        }
        m.events.push("command");
        m.command = value;
    });
}
fn rd32(base: u64, offset: u32) -> u32 {
    MODEL.with_borrow(|m| {
        assert_eq!(m.command & 2, 2);
        match (base, offset) {
            (BASE, CAP_CAPLENGTH) => 0x0100_0040,
            (BASE, CAP_HCSPARAMS1) => 0x0100_0008,
            (BASE, CAP_HCSPARAMS2) => 0,
            (BASE, CAP_HCCPARAMS1) => ((LEGACY - BASE) as u32 / 4) << 16,
            (BASE, CAP_DBOFF) => 0x1000,
            (BASE, CAP_RTSOFF) => 0x2000,
            (LEGACY, 0) => m.support,
            (LEGACY, 4) => 0,
            _ => panic!("unexpected register"),
        }
    })
}
fn wr32(base: u64, offset: u32, value: u32) {
    assert_eq!(base, LEGACY);
    MODEL.with_borrow_mut(|m| match offset {
        0 => {
            assert_eq!(value, m.support | legacy::OS_OWNED);
            m.events.push("request");
            m.support = if m.reject_os {
                1
            } else if m.release {
                value & !legacy::BIOS_OWNED
            } else {
                value
            };
        }
        4 => {
            assert_eq!(m.support, 1 | legacy::OS_OWNED);
            m.events.push("smi");
        }
        _ => panic!("unexpected write"),
    })
}
fn settle_ms(ms: u32) {
    assert_eq!(ms, 10);
    MODEL.with_borrow_mut(|m| m.waited += ms);
}
fn reset(op: u64) -> bool {
    assert_eq!(op, BASE + 0x40);
    MODEL.with_borrow_mut(|m| {
        assert_eq!(m.command & 6, 2);
        m.events.push("reset");
    });
    false
}
fn current(_: &PciDevice) -> bool {
    true
}
fn stop_dma(_: &PciDevice) -> bool {
    MODEL.with_borrow_mut(|m| m.events.push("stop_dma"));
    true
}
fn register(_: PciDevice) {
    panic!("registered a failed probe")
}
fn remove(_: &PciDevice) -> bool {
    unreachable!()
}

mod hotplug {
    pub(super) use super::current;
    use super::*;
    pub(super) fn mapping(bar: u64) -> Option<u64> {
        Some(bar)
    }
    pub(super) fn start<T>(
        _: &PciDevice,
        _: T,
        _: impl FnOnce(&mut T) -> bool,
    ) -> Result<T, StartError> {
        unreachable!()
    }
}

struct XhciController {
    base: u64,
    bar: u64,
    n_ports: u8,
    port_base: u8,
    super_speed: u32,
}
impl XhciController {
    fn new(
        _: &PciDevice,
        _: u64,
        _: u64,
        _: u64,
        _: u8,
        _: usize,
        _: u32,
        _: bool,
    ) -> Result<Self, &'static str> {
        unreachable!()
    }
    fn bdf(&self) -> [u8; 3] {
        unreachable!()
    }
    fn run(&mut self, _: u8, _: u32) -> bool {
        unreachable!()
    }
}
struct Registry {
    hosts: Vec<XhciController>,
}
struct Empty;
static XHCI_CTRL: Empty = Empty;
impl Empty {
    fn lock(&self) -> Registry {
        Registry { hosts: Vec::new() }
    }
}
fn super_speed_ports(_: u64, _: u32) -> u32 {
    unreachable!()
}
fn take_sockets(_: [u8; 3]) {
    unreachable!()
}
fn poll_controller(_: usize, _: bool) {
    unreachable!()
}

fn insert(release: bool, command: u32) -> (bool, Model) {
    MODEL.set(Model {
        release,
        command,
        support: 1 | legacy::BIOS_OWNED,
        ..Default::default()
    });
    (dispatch::apply(PCI, true), MODEL.take())
}

#[test]
fn firmware_timeout_preserves_master_and_blocks_fallback() {
    for command in [4, 6] {
        let (handled, m) = insert(false, command);
        assert!(
            handled,
            "offered firmware-owned controller to another driver"
        );
        assert_eq!(m.command, 6);
        assert_eq!(m.waited, 2000);
        assert_ne!(m.support & legacy::BIOS_OWNED, 0);
        if command == 4 {
            assert_eq!(m.events, ["command", "request"]);
        } else {
            assert_eq!(m.events, ["request"]);
        }
    }
}

#[test]
fn reset_failure_after_handoff_can_offer_quiet_device() {
    let (handled, m) = insert(true, 6);
    assert!(!handled);
    assert_eq!(m.events, ["request", "smi", "command", "reset", "stop_dma"]);
}

#[test]
fn refused_os_semaphore_blocks_reset_and_fallback() {
    MODEL.set(Model {
        command: 6,
        support: 1,
        reject_os: true,
        ..Default::default()
    });
    assert!(dispatch::apply(PCI, true));
    let m = MODEL.take();
    assert_eq!(m.command, 6);
    assert_eq!(m.events, ["request"]);
}

#[test]
fn wake_defers_bus_master_changes_until_firmware_releases_controller() {
    for command in [4, 6] {
        for release in [false, true] {
            MODEL.set(Model {
                command,
                release,
                support: 1 | legacy::BIOS_OWNED,
                ..Default::default()
            });
            let result = fresh::fresh(BASE, BASE + 0x40, &PCI, |_| {
                panic!("allocated before reset")
            });
            assert!(matches!(result, Err(StartError::Retry)));
            let m = MODEL.take();
            let mut expected = Vec::new();
            if command == 4 {
                expected.push("command");
            }
            expected.push("request");
            if release {
                expected.extend(["smi", "command", "reset"]);
            }
            assert_eq!(m.events, expected);
            assert_eq!(m.command, if release { 2 } else { 6 });
            assert_eq!(m.waited, if release { 0 } else { 2000 });
        }
    }
}
