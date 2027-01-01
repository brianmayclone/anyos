// SPDX-License-Identifier: MIT
//! Monitors at drivers since WDDM 2.2. The system turns their detection on, takes the
//! reports one after the other, and reads what the monitor says about itself. Without
//! this a driver knows no signal for it. Layouts from Microsoft's documentation of
//! d3dkmddi.h and dispmprt.h.
use super::super::{context, memory::Run, storport::{field, set}, wdf::call};
use super::{abi::ddi, abi_full::Place, adapter::Adapter, monitor_modes, vidpn};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

/// Kinds of `DXGKARG_DISPLAYDETECTCONTROL`, which has the number of an output below
const POLL_ALL: u32 = 2 << 24;
const DETECT: u32 = 3 << 24;
const IGNORE: u32 = 4 << 24;
/// No pictures may be disturbed.
const GENTLY: u32 = 1 << 28;
/// STATUS_ALREADY_COMPLETE: every report was taken.
const ALL_TAKEN: u32 = 0xff;
/// Values of `DXGK_CONNECTION_STATUS`, as NVIDIA's driver gives them. The documentation has
/// no numbers.
const MONITOR_GONE: u32 = 8;
const MONITOR_THERE: u32 = 10;
/// A driver reports what it finds later. So long the system waits for the first report,
/// and for another one.
const FIRST_MS: u32 = 1000;
const NEXT_MS: u32 = 100;
/// More reports than this in a row are an error of the driver.
const MOST_REPORTS: usize = 64;
/// A block of what a monitor says about itself
const BLOCK: usize = 128;
const MOST_BLOCKS: usize = 4;

fn name(a: &Adapter) -> u64 {
    a as *const Adapter as u64
}
fn knows(a: &Adapter) -> bool {
    a.has_place(Place::DisplayDetectControl) && a.has_place(Place::QueryConnectionChange)
}
fn control(a: &Adapter, what: u32) -> u32 {
    let mut argument = [u64::from(what)];
    a.ask(Place::DisplayDetectControl, argument.as_mut_ptr() as u64)
}

/// Turn the detection on and ask for everything. Returns the outputs with a monitor.
pub(super) fn find(a: &Adapter) -> Vec<u32> {
    if !knows(a) {
        return Vec::new();
    }
    a.changed.store(false, Ordering::Release);
    let (on, asked) = (control(a, DETECT), control(a, POLL_ALL | GENTLY));
    crate::serial_println!("NT display: detection of monitors on {:#x}, asked {:#x}", on, asked);
    reports(a)
}
/// Take the reports of the driver until it is quiet.
pub(super) fn reports(a: &Adapter) -> Vec<u32> {
    let (mut there, mut patience) = (Vec::new(), FIRST_MS);
    if !knows(a) {
        return there;
    }
    for _ in 0..MOST_REPORTS {
        for _ in 0..patience / 20 {
            if a.changed.load(Ordering::Acquire) {
                break;
            }
            context::outside(|| context::pause(20));
        }
        a.changed.store(false, Ordering::Release);
        let Some((output, status)) = report(a) else {
            if patience == NEXT_MS { break } else { patience = NEXT_MS; continue }
        };
        patience = NEXT_MS;
        // The next one is asked for at once.
        a.changed.store(true, Ordering::Release);
        there.retain(|o| *o != output);
        if status == MONITOR_THERE {
            there.push(output);
        } else if status == MONITOR_GONE {
            monitor_modes::gone(name(a), Some(output));
            crate::serial_println!("NT display: no monitor at output {} any more", output);
        }
    }
    a.changed.store(false, Ordering::Release);
    there
}
/// `DXGKARG_QUERYCONNECTIONCHANGE`: number, output and status, then what was found
fn report(a: &Adapter) -> Option<(u32, u32)> {
    let mut argument = [0u64; 8];
    let status = a.ask(Place::QueryConnectionChange, argument.as_mut_ptr() as u64);
    if status != 0 {
        if status != ALL_TAKEN {
            crate::serial_println!("NT display: reports of monitors end with {:#x}", status);
        }
        return None;
    }
    let found = argument[1] as u32;
    let (output, kind) = (found & 0xff_ffff, found >> 24 & 15);
    crate::serial_println!("NT display: report {} of output {}: status {}, link {:#x}", argument[0], output, kind, argument[1] >> 32);
    Some((output, kind))
}

/// Read what the monitor at this output says about itself, as the system does before it
/// asks for modes. The driver learns it that way. Its contents stay out of the log.
pub(super) fn describe(a: &Adapter, output: u32) {
    let blocks = read(a, output);
    monitor_modes::connected(name(a), output, &blocks);
}
/// All blocks up to the first that is missing or damaged
fn read(a: &Adapter, output: u32) -> Vec<u8> {
    let mut all = Vec::new();
    let Some(page) = Run::new(4096) else { return all };
    let mut blocks = 1;
    a.natural.store(0, Ordering::Release);
    let mut i = 0;
    while i < blocks {
        // DXGK_DEVICE_DESCRIPTOR: place, length, buffer
        let text = unsafe { page.ptr.add(0x100 + i * BLOCK) };
        let status = unsafe {
            set(page.ptr, 0, (i * BLOCK) as u32);
            set(page.ptr, 4, BLOCK as u32);
            set(page.ptr, 8, text as u64);
            call!(a.function(ddi::DEVICE_DESCRIPTOR), a.device(), output, page.ptr as u64) as u32
        };
        let right = (0..BLOCK).fold(0u8, |sum, at| sum.wrapping_add(unsafe { field(text, at) })) == 0;
        crate::serial_println!("NT display: part {} of the monitor at output {}: {:#x}, sum right {}", i, output, status, right);
        if status as i32 != 0 || !right {
            return all;
        }
        let block = unsafe { core::slice::from_raw_parts(text as *const u8, BLOCK) };
        all.extend_from_slice(block);
        if i == 0 {
            if let Some((width, height)) = vidpn::natural(block) {
                crate::serial_println!("NT display: the monitor at output {} fits {}x{}", output, width, height);
                a.natural.store(u64::from(width) << 32 | u64::from(height), Ordering::Release);
            }
            blocks = (1 + unsafe { field::<u8>(text, 126) } as usize).min(MOST_BLOCKS);
        }
        i += 1;
    }
    all
}
/// Before the driver stops. It reports nothing more.
pub(super) fn leave(a: &Adapter) {
    if knows(a) {
        let off = control(a, IGNORE);
        crate::serial_println!("NT display: detection of monitors off {:#x}", off);
    }
}
