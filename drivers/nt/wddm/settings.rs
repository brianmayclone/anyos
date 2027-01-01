// SPDX-License-Identifier: MIT
//! Power settings that a display driver wants to hear about. As in Windows, it hears the
//! present value as soon as it asks, and each other one later. A driver that never hears
//! whether the computer has mains power has to assume the worst.
//! After Microsoft's public documentation of PoRegisterPowerSettingCallback.
use super::super::{context, wdf::call};
use crate::{arch::x86::power, sync::spinlock::Spinlock, task::scheduler::current_tid};
use core::sync::atomic::{AtomicU64, Ordering};

#[path = "settings/values.rs"]
mod values;
use values::{value, Guid, State, Wish, Wishes};

const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const NO_MEMORY: u32 = 0xc000_009a;
const TOO_SMALL: u32 = 0xc000_0023;
static WISHES: Spinlock<Wishes> = Spinlock::new(Wishes::new());

fn now() -> State {
    State { battery: power::on_battery(), profile: power::active_profile() }
}
fn owner() -> Option<usize> {
    context::domain().map(|d| core::ptr::from_ref(d) as usize)
}

pub(super) unsafe extern "win64" fn register(_device: u64, setting: *const Guid, run: u64, context: u64, out: *mut u64) -> u32 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let Some(owner) = owner().filter(|_| !setting.is_null() && run != 0 && !out.is_null()) else { return INVALID };
    let setting = setting.read_unaligned();
    let known = value(&setting, now()).is_some();
    crate::serial_println!("NT display: the driver wants to hear about the power setting {:02x?}, known {}", setting, known);
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    // The routine may look at it.
    out.write(handle);
    if !WISHES.lock().add(Wish { handle, owner, setting, run, context, told: None }) {
        return NO_MEMORY;
    }
    look();
    0
}
pub(super) extern "win64" fn unregister(handle: u64) -> u32 {
    let Some(owner) = owner() else { return INVALID };
    let found = WISHES.lock().remove(handle, owner);
    // Its memory may go as soon as this returns. The routine itself may also call this.
    let own = current_tid();
    while found && WISHES.lock().busy(handle, own) && !context::domain().is_none_or(|d| d.dead()) {
        // Out of the gate of the driver, which the other thread needs to finish
        context::outside(|| context::pause(1));
    }
    if found { 0 } else { INVALID }
}
/// Tells the driver of this thread what it has not heard yet. The control thread of a card
/// does it beside its other work.
pub(super) unsafe fn look() {
    let Some(owner) = owner() else { return };
    let own = current_tid();
    loop {
        // The lock ends before the driver is called.
        let next = WISHES.lock().next(owner, own, now());
        let Some((wish, value)) = next else { return };
        crate::serial_println!("NT display: power setting {:02x?} is {:02x?}", &wish.setting[..4], value);
        let (setting, data) = (wish.setting, value.data());
        call!(wish.run, &raw const setting as u64, data.0.as_ptr() as u64, data.1 as u64, wish.context);
        WISHES.lock().told(wish.handle, own);
    }
}
/// The driver has ended.
pub(super) fn end(domain: &context::Domain) {
    WISHES.lock().end(core::ptr::from_ref(domain) as usize);
}
/// SystemBatteryState
const BATTERY: u32 = 5;
pub(super) unsafe extern "win64" fn information(level: u32, _: u64, given: u32, out: *mut [u8; 32], wanted: u32) -> u32 {
    if level == BATTERY && given == 0 && !out.is_null() {
        if wanted < 32 {
            return TOO_SMALL;
        }
        let state = values::battery(power::on_battery(), crate::arch::x86::acpi_pm::power_sources());
        out.write_unaligned(state);
        crate::serial_println!("NT display: the driver asks for the battery, mains power {}, a battery {}", state[0], state[1]);
        return 0;
    }
    static SEEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let first = SEEN.get(level as usize / 64).is_some_and(|s| s.fetch_or(1 << (level % 64), Ordering::Relaxed) & 1 << (level % 64) == 0);
    if first {
        crate::serial_println!("NT display: power information {} is not there, {} bytes given, {} wanted", level, given, wanted);
    }
    UNSUPPORTED
}
