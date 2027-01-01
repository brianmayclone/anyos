// SPDX-License-Identifier: MIT
//! The message interrupts of a graphics card stay as the system has set them. A driver that
//! resets its card writes back what it has saved of the configuration space. If that turns
//! the older kind of messages on, or the reset empties the table, the card never
//! interrupts again and its driver waits for ever.
use super::super::interrupt::{self, Message};
use crate::{
    drivers::{pci::{self, PciDevice}, pci_msi},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

/// Time between two looks at the card. It is set right only after two in a row, because
/// its driver may just be resetting it.
const EVERY_MS: u32 = 1000;
/// Lines in the log about one card
const LINES: u32 = 8;

/// Places of both capabilities in the configuration space. The card uses the table if it has one.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Places {
    pub single: Option<u8>,
    pub table: Option<u8>,
}
impl Places {
    /// The byte with the switches, which of them are set and which are not
    fn switches(self) -> [Option<(u32, u8, u8)>; 2] {
        [
            self.single.map(|at| if self.table.is_some() { (u32::from(at) + 2, 0, 1) } else { (u32::from(at) + 2, 1, 0) }),
            self.table.map(|at| (u32::from(at) + 3, 0x80, 0x40)),
        ]
    }
    /// What may be written there instead of this value
    pub fn keep(self, at: u32, width: u32, value: u32) -> u32 {
        self.switches().into_iter().flatten().fold(value, |value, (place, on, off)| {
            let Some(shift) = place.checked_sub(at).filter(|n| *n < width).map(|n| n * 8) else { return value };
            value & !(u32::from(off) << shift) | u32::from(on) << shift
        })
    }
    /// Whether one of these bytes is written
    pub fn touched(self, at: u32, width: u32) -> bool {
        self.switches().into_iter().flatten().any(|(place, ..)| (at..at + width).contains(&place))
    }
}

struct Kept {
    device: PciDevice,
    places: Places,
    messages: Vec<Message>,
    /// The driver wrote to the switches, so the table may have been emptied as well.
    suspect: bool,
    lines: u32,
}
static ALL: Spinlock<Vec<Kept>> = Spinlock::new(Vec::new());
/// There is a watcher. Only changed while `ALL` is locked, so that there is never a second one.
static WATCHED: AtomicBool = AtomicBool::new(false);

fn same(a: &PciDevice, b: (u8, u8, u8)) -> bool {
    (a.bus, a.device, a.function) == b
}

/// From now on, until `end`
pub(super) fn begin(p: &PciDevice, messages: &[Message]) {
    let places = Places {
        single: pci_msi::find_msi_cap(p).map(|cap| cap.offset),
        table: pci_msi::find_msix_cap(p).map(|cap| cap.offset),
    };
    let kept = Kept { device: p.clone(), places, messages: messages.to_vec(), suspect: false, lines: 0 };
    let first = {
        let mut all = ALL.lock();
        all.retain(|k| !same(&k.device, (p.bus, p.device, p.function)));
        all.push(kept);
        !WATCHED.swap(true, Ordering::Relaxed)
    };
    if first {
        if scheduler::spawn_worker(watch, 50, "nt_messages") == 0 {
            WATCHED.store(false, Ordering::Relaxed);
        }
    }
}
pub(in super::super) fn end(p: &PciDevice) {
    ALL.lock().retain(|k| !same(&k.device, (p.bus, p.device, p.function)));
}

/// A driver writes to the configuration space of a device: the value that goes there.
pub(in super::super) fn written(bus: u8, device: u8, function: u8, at: u32, width: u32, value: u32) -> u32 {
    let mut all = ALL.lock();
    let Some(k) = all.iter_mut().find(|k| same(&k.device, (bus, device, function))) else { return value };
    if !k.places.touched(at, width) {
        return value;
    }
    k.suspect = true;
    let kept = k.places.keep(at, width, value);
    let tell = kept != value && k.lines < LINES;
    k.lines += u32::from(tell);
    drop(all);
    if tell {
        crate::serial_println!("NT display: the driver writes {:#x} to the switches of its messages at {:#x}, {:#x} stays", value, at, kept);
    }
    kept
}

/// What is wrong with the card right now. None if it does not answer at all.
fn wrong(p: &PciDevice, places: Places, messages: &[Message], table: bool) -> Option<bool> {
    let mut bad = false;
    for (at, on, off) in places.switches().into_iter().flatten() {
        // Capabilities are in the first 256 bytes.
        let now = pci::config_access(p.bus, p.device, p.function, at as u8 & !3, 4, None).filter(|v| *v != u32::MAX)?;
        let byte = (now >> (at % 4 * 8)) as u8;
        bad |= byte & on != on || byte & off != 0;
    }
    if table && !bad && places.table.is_some() {
        bad = messages.iter().enumerate().any(|(i, m)| interrupt::aims(p, i as u32) != Some((m.address, m.vector.into())));
    }
    Some(bad)
}

extern "C" fn watch() {
    let mut before: Vec<(u8, u8, u8)> = Vec::new();
    loop {
        super::super::context::pause(EVERY_MS);
        let all: Vec<_> = {
            let mut all = ALL.lock();
            if all.is_empty() {
                WATCHED.store(false, Ordering::Relaxed);
                break;
            }
            all.iter_mut().map(|k| (k.device.clone(), k.places, k.messages.clone(), k.suspect)).collect()
        };
        let mut now = Vec::new();
        for (p, places, messages, suspect) in all {
            let at = (p.bus, p.device, p.function);
            match wrong(&p, places, &messages, suspect) {
                None => {}
                Some(true) if !before.contains(&at) => now.push(at),
                Some(bad) => {
                    if bad {
                        repair(&p, places, &messages);
                    }
                    if let Some(k) = ALL.lock().iter_mut().find(|k| same(&k.device, at)) {
                        k.suspect = bad;
                    }
                }
            }
        }
        before = now;
    }
    scheduler::exit_current(0);
}

fn repair(p: &PciDevice, places: Places, messages: &[Message]) {
    for (at, ..) in places.switches().into_iter().flatten() {
        let (at, access) = (at as u8 & !1, |v| pci::config_access(p.bus, p.device, p.function, at as u8 & !1, 2, v));
        if let Some(now) = access(None) {
            let right = places.keep(at.into(), 2, now);
            crate::serial_println!("NT display: switches of the messages at {:#x} were {:#x}, now {:#x}", at, now, right);
            // Off first: a virtual machine sets them up only when they are turned on.
            if Some(at) == places.table.map(|at| at + 2) {
                access(Some(right & !0x8000));
            }
            access(Some(right));
        }
    }
    if places.table.is_some() {
        let done = messages.iter().enumerate().filter(|(i, m)| interrupt::route(p, *i as u32, Some(m), Some(false))).count();
        crate::serial_println!("NT display: {} of {} messages of the card set again", done, messages.len());
    }
}

/// The switches stay whatever the driver writes, and nothing else changes.
#[cfg(feature = "kunit")]
pub(crate) fn test_switches(ctx: &mut crate::kunit::TestContext) {
    let both = Places { single: Some(0x68), table: Some(0xb0) };
    for (at, width, value, right) in [
        (0x6a, 2, 0x0081, 0x0080), // the older kind stays off
        (0x68, 4, 0x0081_7805, 0x0080_7805),
        (0xb2, 2, 0x0003, 0x8003), // the table stays on
        (0xb0, 4, 0xc003_0011, 0x8003_0011),
        (0xb3, 1, 0x40, 0x80),
        (0xb0, 2, 0x0011, 0x0011),
        (0x04, 2, 0x0007, 0x0007),
    ] {
        ctx.expect_true(both.keep(at, width, value) == right, "with a table");
    }
    let single = Places { single: Some(0x68), table: None };
    ctx.expect_true(single.keep(0x6a, 2, 0x0080) == 0x0081, "without a table the older kind stays on");
    ctx.expect_true(both.touched(0x68, 4) && !both.touched(0x68, 2) && !both.touched(0xb4, 4), "which writes matter");
}
