// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/xhci_fresh.rs
use std::cell::RefCell;

#[path = "../../drivers/usb/xhci/access.rs"]
mod access;
use access::Access;
#[path = "../../drivers/usb/xhci/recover/fresh.rs"]
mod fresh;

const CAP_HCSPARAMS1: u32 = 4;
const CAP_HCSPARAMS2: u32 = 8;
const CAP_HCCPARAMS1: u32 = 16;
struct PciDevice {
    bus: u8,
    device: u8,
    function: u8,
}
const PCI: PciDevice = PciDevice {
    bus: 3,
    device: 4,
    function: 1,
};
type ResultHC<T> = Result<T, &'static str>;
#[derive(Debug, PartialEq)]
enum StartError {
    Retry,
}
#[derive(Debug, PartialEq)]
struct XhciController;

#[derive(Default)]
struct Model {
    lost_after: Option<&'static str>,
    trace: Vec<&'static str>,
    slots: u32,
    command: u32,
    decoded: u32,
    expected_write: u32,
    readback: u32,
}
thread_local!(static MODEL: RefCell<Model> = RefCell::default());

fn record(event: &'static str) {
    MODEL.with_borrow_mut(|m| m.trace.push(event));
}

mod hotplug {
    use super::*;
    pub(super) fn current(_: &PciDevice) -> bool {
        MODEL.with_borrow(|m| m.lost_after.is_none_or(|step| !m.trace.contains(&step)))
    }
    pub(super) fn start<T>(
        _: &PciDevice,
        mut c: T,
        run: impl FnOnce(&mut T) -> bool,
    ) -> Result<T, StartError> {
        assert!(run(&mut c));
        Ok(c)
    }
}

fn rd32(base: u64, register: u32) -> u32 {
    assert_eq!(base, 0x1000);
    record("mmio");
    match register {
        CAP_HCSPARAMS1 => MODEL.with_borrow(|m| m.slots),
        CAP_HCSPARAMS2 => (1 << 21) | (3 << 27),
        CAP_HCCPARAMS1 => 5,
        _ => panic!("unexpected register"),
    }
}
fn take_from_firmware(base: u64, capabilities: u32) -> bool {
    assert_eq!((base, capabilities), (0x1000, 5));
    record("handoff");
    true
}
fn reset(op: u64) -> bool {
    assert_eq!(op, 0x1040);
    record("reset");
    true
}
fn pci_config_read32(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    assert_eq!((bus, dev, func, offset), (3, 4, 1, 4));
    MODEL.with_borrow_mut(|m| {
        if m.trace.contains(&"handoff") && !m.trace.contains(&"reset") {
            m.trace.push("ownership");
            m.command
        } else if !m.trace.contains(&"reset") {
            if m.trace.contains(&"decode") {
                m.trace.push("decoded");
                m.command = m.decoded;
                m.decoded
            } else {
                m.trace.push("wake");
                m.command
            }
        } else if m.trace.contains(&"write") {
            m.trace.push("readback");
            m.readback
        } else {
            m.trace.push("read");
            m.command
        }
    })
}
fn pci_config_write32(bus: u8, dev: u8, func: u8, offset: u8, value: u32) {
    assert_eq!((bus, dev, func, offset), (3, 4, 1, 4));
    if MODEL.with_borrow(|m| m.trace.contains(&"reset")) {
        assert_eq!(value, 0x106);
        record("write");
    } else if MODEL.with_borrow(|m| m.trace.contains(&"handoff")) {
        assert_eq!(value, 0x102);
        record("disable");
        MODEL.with_borrow_mut(|m| m.command = value);
    } else {
        assert_eq!(value, MODEL.with_borrow(|m| m.expected_write));
        record("decode");
    }
}
impl XhciController {
    fn run(&mut self, slots: u8, caps: u32) -> bool {
        assert_eq!((slots, caps), (8, 5));
        record("run");
        true
    }
}

fn attempt(
    lost_after: Option<&'static str>,
    slots: u32,
    command: u32,
    readback: u32,
) -> (Result<XhciController, StartError>, Vec<&'static str>) {
    simulate(lost_after, slots, command, 0x102, readback)
}

fn simulate(
    lost_after: Option<&'static str>,
    slots: u32,
    command: u32,
    decoded: u32,
    readback: u32,
) -> (Result<XhciController, StartError>, Vec<&'static str>) {
    MODEL.set(Model {
        decoded,
        expected_write: (command & 0xffff) | 2,
        lost_after,
        slots,
        command,
        readback,
        trace: vec!["before"],
    });
    let result = fresh::fresh(0x1000, 0x1040, &PCI, |buffers| {
        assert_eq!(buffers, 35);
        record("allocate");
        Ok(XhciController)
    });
    (result, MODEL.take().trace)
}

#[test]
fn changed_mapping_stops_recovery() {
    for (stage, forbidden) in [
        ("before", "wake"),
        ("decoded", "mmio"),
        ("handoff", "reset"),
        ("reset", "read"),
        ("allocate", "read"),
        ("readback", "run"),
    ] {
        let (result, trace) = attempt(Some(stage), 8, 0x100, 0x106);
        assert_eq!(result, Err(StartError::Retry));
        if stage == "reset" {
            assert!(trace.ends_with(&["reset", "allocate"]));
        }
        assert!(
            trace.contains(&stage) && !trace.contains(&forbidden),
            "{trace:?}"
        );
    }
}

#[test]
fn command_must_be_readable_and_confirm_both_bits() {
    let (result, trace) = attempt(None, 8, 0xabcd_ffff, 0x106);
    assert_eq!(result, Err(StartError::Retry));
    assert!(trace == ["before", "wake"]);
    for readback in [0x100, 0x102, 0x104, 0x1234_ffff, u32::MAX] {
        let (result, trace) = attempt(None, 8, 0xabcd_0100, readback);
        assert_eq!(result, Err(StartError::Retry), "{readback:#x}");
        assert!(trace.contains(&"readback") && !trace.contains(&"run"));
    }
}

#[test]
fn no_slots_no_reset() {
    for slots in [0, 0x0100_0000, u32::MAX] {
        let (result, trace) = attempt(None, slots, 0x100, 0x106);
        assert_eq!(result, Err(StartError::Retry));
        assert!(
            trace.contains(&"mmio") && !trace.contains(&"handoff") && !trace.contains(&"reset")
        );
    }
}

#[test]
fn confirmed_command_allows_new_rings() {
    let (result, trace) = attempt(None, 0x0100_0008, 0xabcd_0100, 0xabcd_0106);
    assert_eq!(result, Ok(XhciController));
    assert_eq!(
        trace,
        [
            "before",
            "wake",
            "decode",
            "decoded",
            "mmio",
            "mmio",
            "mmio",
            "handoff",
            "ownership",
            "reset",
            "allocate",
            "read",
            "write",
            "readback",
            "run"
        ]
    );
}

#[test]
fn bus_master_is_disabled_between_handoff_and_reset() {
    let (result, trace) = attempt(None, 8, 0x106, 0x106);
    assert_eq!(result, Ok(XhciController));
    assert!(trace.starts_with(&["before", "wake", "mmio"]));
    assert!(trace
        .windows(5)
        .any(|s| s == ["handoff", "ownership", "disable", "ownership", "reset"]));
    let (result, trace) = attempt(None, 8, 0x102, 0x106);
    assert_eq!(result, Ok(XhciController));
    assert!(trace.starts_with(&["before", "wake", "mmio"]));
    for decoded in [0x100, 0x104, 0x102, u32::MAX] {
        let (result, trace) = simulate(None, 8, 0x104, decoded, 0x106);
        assert_eq!(result, Err(StartError::Retry));
        assert_eq!(trace, ["before", "wake", "decode", "decoded"]);
    }
}

#[test]
fn firmware_handoff_preserves_master_and_never_echoes_status() {
    for (command, decoded, accepted) in [
        (0xabcd_0100, 0x102, true),
        (0xabcd_0104, 0x106, true),
        (0xabcd_0100, 0x106, false),
        (0xabcd_0104, 0x102, false),
        (0xabcd_0100, 0xffff, false),
    ] {
        MODEL.set(Model {
            command,
            decoded,
            expected_write: (command & 0xffff) | 2,
            ..Model::default()
        });
        assert_eq!(Access::Firmware.set(&PCI), accepted);
        assert_eq!(MODEL.take().trace, ["wake", "decode", "decoded"]);
    }
}

#[test]
fn firmware_probe_requires_current_mapping_even_after_decode() {
    for stage in ["before", "decoded"] {
        MODEL.set(Model {
            lost_after: Some(stage),
            trace: vec!["before"],
            command: 0x100,
            expected_write: 0x102,
            decoded: 0x102,
            ..Model::default()
        });
        assert!(!Access::Firmware.set(&PCI));
        assert_eq!(MODEL.take().trace.last(), Some(&stage));
    }
}
