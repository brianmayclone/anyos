// SPDX-License-Identifier: MIT
//! Brightness of the built-in display. The power worker makes every change,
//! because the firmware's way needs its methods. Order: the native graphics
//! driver, the pulse signal of Intel chipsets, the firmware.
use super::events;
use crate::{arch::x86::pad_host::DeviceMapping, drivers::pci, sync::spinlock::Spinlock};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[path = "../../../../../drivers/gpu/intel/backlight.rs"]
mod intel;

extern "C" {
    fn anyos_panel_level() -> u32;
    fn anyos_panel_set(percent: u32) -> u32;
}
const NONE: u32 = u32::MAX;
static LEVEL: AtomicU32 = AtomicU32::new(NONE);
static WANTED: AtomicU32 = AtomicU32::new(NONE);
/// Lowest level that still shows a picture
const VISIBLE: u32 = 5;
static IS_DARK: AtomicBool = AtomicBool::new(false);

/// A native graphics driver takes the brightness over. Percent, 0..=100.
/// Both run on a normal kernel thread and may sleep.
#[derive(Clone, Copy)]
pub(crate) struct Driver {
    pub(crate) get: fn() -> Option<u32>,
    pub(crate) set: fn(u32) -> bool,
}
static DRIVER: Spinlock<Option<Driver>> = Spinlock::new(None);
pub(crate) fn register(driver: Option<Driver>) {
    *DRIVER.lock() = driver;
    REFRESH.store(1, Ordering::Release);
    events::wake();
}
static REFRESH: AtomicU32 = AtomicU32::new(0);
/// Dark because nobody uses the computer: 1 on, 2 off again
static DARK: AtomicU32 = AtomicU32::new(0);
pub(crate) fn rest(on: bool) -> bool {
    if get().is_none() {
        return false;
    }
    DARK.store(if on { 1 } else { 2 }, Ordering::Release);
    events::wake();
    true
}

struct Window(DeviceMapping);
impl intel::Registers for Window {
    fn read(&self, at: u32) -> u32 {
        unsafe { ((self.0.base() + u64::from(at & 0xfff)) as *const u32).read_volatile() }
    }
    fn write(&self, at: u32, value: u32) {
        unsafe { ((self.0.base() + u64::from(at & 0xfff)) as *mut u32).write_volatile(value) }
    }
}
static INTEL: Spinlock<Option<(Window, intel::Layout)>> = Spinlock::new(None);
fn find_intel() -> Option<(Window, intel::Layout)> {
    let bridge = pci::devices().into_iter().find(|d| (d.bus, d.device, d.function) == (0, 31, 0) && d.vendor_id == 0x8086)?;
    let gpu = pci::devices().into_iter().find(|d| (d.bus, d.device, d.function) == (0, 2, 0) && d.vendor_id == 0x8086 && d.class_code == 3)?;
    let layout = intel::layout(bridge.device_id)?;
    // Memory window on, and the device awake
    if pci::pci_config_read16(0, 2, 0, 4) & 2 == 0 || gpu.bars[0] & 7 != 4 {
        return None;
    }
    let base = u64::from(gpu.bars[1]) << 32 | u64::from(gpu.bars[0] & !15);
    let window = Window(DeviceMapping::new(base.checked_add(0xc_8000)?, 4096)?);
    intel::get(&window, layout).map(|_| (window, layout))
}

fn read() -> Option<u32> {
    // The driver may sleep, so not under the lock
    let driver = *DRIVER.lock();
    if let Some(level) = driver.and_then(|d| (d.get)()) {
        return Some(level);
    }
    if let Some((window, layout)) = &*INTEL.lock() {
        return intel::get(window, *layout);
    }
    Some(unsafe { anyos_panel_level() }).filter(|l| *l <= 100)
}
fn write(percent: u32) -> bool {
    let driver = *DRIVER.lock();
    if let Some(driver) = driver.filter(|d| (d.get)().is_some()) {
        return (driver.set)(percent);
    }
    if let Some((window, layout)) = &*INTEL.lock() {
        return intel::set(window, *layout, percent);
    }
    unsafe { anyos_panel_set(percent) != 0 }
}

/// On the power worker, once the firmware is ready
pub(super) fn start() {
    *INTEL.lock() = find_intel();
    let level = read();
    LEVEL.store(level.unwrap_or(NONE), Ordering::Release);
    if let Some(level) = level {
        crate::serial_println!("[backlight] {}% by {}", level,
            if INTEL.lock().is_some() { "Intel graphics" } else { "the firmware" });
    }
}
/// On the power worker: carry out what was asked.
pub(super) fn work() {
    if REFRESH.swap(0, Ordering::AcqRel) != 0 && !IS_DARK.load(Ordering::Acquire) {
        LEVEL.store(read().unwrap_or(NONE), Ordering::Release);
    }
    follow();
    match DARK.swap(0, Ordering::AcqRel) {
        1 => dark(true),
        2 => dark(false),
        _ => {}
    }
    let wanted = WANTED.swap(NONE, Ordering::AcqRel);
    if wanted <= 100 && !write(wanted) {
        LEVEL.store(read().unwrap_or(NONE), Ordering::Release);
    }
}
/// A graphics driver changes the level itself when it turns the display on.
/// Small differences are rounding.
fn follow() {
    if IS_DARK.load(Ordering::Acquire) || WANTED.load(Ordering::Acquire) != NONE {
        return;
    }
    let driver = *DRIVER.lock();
    if let Some(level) = driver.and_then(|d| (d.get)()).filter(|l| *l <= 100) {
        if get().map_or(true, |known| known.abs_diff(level) > 2) {
            LEVEL.store(level, Ordering::Release);
        }
    }
}
/// On the power worker: no light at all, or back to what it was.
pub(super) fn dark(on: bool) {
    if on {
        follow();
    }
    let Some(level) = get() else { return };
    let level = level.max(VISIBLE);
    IS_DARK.store(on, Ordering::Release);
    if DRIVER.lock().is_none() {
        if let Some((window, layout)) = &*INTEL.lock() {
            if on {
                intel::off(window, *layout);
            } else {
                intel::set(window, *layout, level);
            }
            return;
        }
    }
    write(if on { 0 } else { level });
}
/// Percent, or none if this computer has no display to dim
pub(crate) fn get() -> Option<u32> {
    Some(LEVEL.load(Ordering::Acquire)).filter(|l| *l <= 100)
}
pub(crate) fn set(percent: u32) -> bool {
    if get().is_none() {
        return false;
    }
    let percent = percent.clamp(VISIBLE, 100);
    LEVEL.store(percent, Ordering::Release);
    WANTED.store(percent, Ordering::Release);
    events::wake();
    true
}
