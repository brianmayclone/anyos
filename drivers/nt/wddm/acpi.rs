// SPDX-License-Identifier: MIT
//! Methods of the firmware for the driver of a card: `DxgkCbEvalAcpiMethod`, and
//! the requests with 0x32 to a device of the bus. In a notebook the BIOS of the
//! second card is only there. See `methods.rs` for the structures.
use super::super::{context, storport::field};
use super::{adapter, methods};
use crate::{
    arch::x86::acpi_pm::methods::{hand_in, Answer, Call, End},
    drivers::pci::{self, PciDevice},
    sync::spinlock::Spinlock,
};
use alloc::{sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

const OK: u32 = 0;
const FAILED: u32 = 0xc000_0001;
const INVALID: u32 = 0xc000_000d;
const NO_REQUEST: u32 = 0xc000_0010;
const TOO_SMALL: u32 = 0xc000_0023;
const NOT_FOUND: u32 = 0xc000_0034;
const LATE: u32 = 0xc000_00b5;
const UNSUPPORTED: u32 = 0xc000_00bb;
const OVERFLOW: u32 = 0x8000_0005;
/// More than any method returns
const MOST: usize = 1 << 20;
/// A driver that stands still for ten seconds counts as one that hangs.
const PATIENCE_MS: u32 = 5_000;

/// `_ADR` of each bridge on the way to a device and of the device itself
fn path(p: &PciDevice) -> Option<Vec<u32>> {
    let all = pci::devices();
    let address = |p: &PciDevice| u32::from(p.device) << 16 | u32::from(p.function);
    let (mut path, mut bus) = (Vec::from([address(p)]), p.bus);
    while bus != 0 {
        let above = all.iter().find(|b| {
            b.class_code == 6 && b.header_type & 0x7f == 1
                && pci::config_access(b.bus, b.device, b.function, 0x19, 1, None) == Some(bus.into())
        })?;
        if above.bus >= bus || path.len() == 7 {
            return None;
        }
        path.insert(0, address(above));
        bus = above.bus;
    }
    Some(path)
}

/// `child`: a device below the card, by the lower half of its `_ADR`
fn evaluate(p: &PciDevice, child: Option<u32>, asked: methods::Asked, room: usize) -> Result<Answer, u32> {
    // It sleeps until the answer comes.
    if context::irql() >= 2 {
        return Err(UNSUPPORTED);
    }
    let mut path = path(p).ok_or(UNSUPPORTED)?;
    path.extend(child);
    let call = Arc::new(Call {
        path,
        method: asked.method,
        input: asked.input,
        count: asked.count,
        room: room.min(MOST),
        answer: Spinlock::new(None),
    });
    if !hand_in(&call) {
        return Err(UNSUPPORTED);
    }
    let mut answer = None;
    context::within(PATIENCE_MS, || {
        answer = call.answer.lock().take();
        answer.is_some()
    });
    let end = answer.as_ref().map(|a| a.end);
    static SHOWN: AtomicU32 = AtomicU32::new(0);
    if SHOWN.fetch_add(1, Ordering::Relaxed) < 60 {
        let name = core::str::from_utf8(&call.method).unwrap_or("").trim_end_matches('\0');
        let bytes = answer.as_ref().map_or(0, |a| a.bytes);
        crate::serial_println!("NT display: method {} of the firmware: {:?}, {} bytes", name, end, bytes);
    }
    match end {
        Some(End::Done) => answer.ok_or(FAILED),
        // A card that the firmware does not name
        Some(End::NoDevice) => Err(UNSUPPORTED),
        Some(End::NoMethod) => Err(NOT_FOUND),
        Some(End::Invalid) => Err(INVALID),
        Some(End::Failed) => Err(FAILED),
        None => Err(LATE),
    }
}
/// Status and number of bytes written. Without `out` the driver wants no result.
unsafe fn run(p: &PciDevice, child: Option<u32>, asked: Option<methods::Asked>, out: *mut u8, bytes: usize) -> (u32, u64) {
    let Some(asked) = asked else { return (INVALID, 0) };
    let room = if out.is_null() { Some(0) } else { methods::room(bytes) };
    let Some(room) = room else { return (TOO_SMALL, 0) };
    let answer = match evaluate(p, child, asked, room) {
        Ok(answer) => answer,
        Err(status) => return (status, 0),
    };
    if out.is_null() {
        return (OK, 0);
    }
    let (data, fits) = methods::result(&answer.data, answer.bytes, answer.count, bytes);
    out.copy_from_nonoverlapping(data.as_ptr(), data.len());
    if fits { (OK, data.len() as u64) } else { (OVERFLOW, 0) }
}

/// `DxgkCbEvalAcpiMethod`
pub(super) unsafe extern "win64" fn callback(
    handle: u64, device: u32, input: *mut u8, input_bytes: u32, out: *mut u8, bytes: u32,
) -> u32 {
    /// DISPLAY_ADAPTER_HW_ID
    const CARD: u32 = u32::MAX;
    let Some(a) = adapter::own(handle) else { context::abandon("display driver used a wrong handle") };
    if input.is_null() || !(16..=MOST as u32).contains(&input_bytes) {
        return INVALID;
    }
    let asked = methods::asked(core::slice::from_raw_parts(input, input_bytes as usize), true);
    let child = (device != CARD).then_some(0xffff_0000 | device & 0xffff);
    let (status, _) = run(&a.host.device, child, asked, out, bytes as usize);
    // Whatever stood there, the driver finds the usual word afterwards.
    input.cast::<u32>().write_unaligned(methods::COMPLEX);
    status
}

/// A request to a device of the bus. `stack` is the stack location with the
/// parameters. `own`: `IoBuildDeviceIoControlRequest` made it, so the result goes
/// to the buffer of the driver and not to the one of the system.
pub(super) unsafe fn request(p: &PciDevice, irp: *mut u8, stack: *const u8, own: bool) -> (u32, u64) {
    let (code, bytes, input_bytes): (u32, u32, u32) = (field(stack, 0x18), field(stack, 0x08), field(stack, 0x10));
    // IOCTL_ACPI_EVAL_METHOD and its form for names with a path, each also for
    // drivers that do not wait
    if !matches!(code, 0x32_c000 | 0x32_c004 | 0x32_c018 | 0x32_c01c) {
        crate::serial_println!("NT display: ACPI request {:#x} is not supported", code);
        return (NO_REQUEST, 0);
    }
    let input: *const u8 = field(irp, 0x18);
    let out: *mut u8 = if own { field(irp, 0x70) } else { input.cast_mut() };
    if input.is_null() || input_bytes as usize > MOST {
        return (INVALID, 0);
    }
    let asked = methods::asked(core::slice::from_raw_parts(input, input_bytes as usize), false);
    let (status, done) = run(p, None, asked, out, bytes as usize);
    (if status == UNSUPPORTED { NO_REQUEST } else { status }, done)
}
