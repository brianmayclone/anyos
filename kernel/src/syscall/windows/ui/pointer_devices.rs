//! Per-window subscriptions to native touchpad arrival and removal.
//! Touchpad drivers currently expose no pen proximity reports.
use super::*;

fn devices() -> u64 {
    let usb = crate::drivers::usb::hid::touchpad_mask();
    let i2c = crate::drivers::input::i2c_hid::is_available();
    (usb as u64) << 1 | i2c as u64
}

#[derive(Clone, Copy)]
pub(super) struct Watch {
    seen: u64,
    _notify_range: bool,
}

impl Watch {
    fn next(&mut self, current: u64) -> Option<(u32, u32)> {
        let changes = self.seen ^ current;
        if changes == 0 {
            return None;
        }
        let bit = changes.trailing_zeros();
        self.seen ^= 1u64 << bit;
        let change = if current & (1u64 << bit) != 0 { 1 } else { 2 };
        Some((change, bit + 1))
    }
}

pub(super) fn register(pd: u64, hwnd: u64, range: bool) -> Result<u64, u32> {
    let mut table = WXE_PROCESSES.lock();
    let p = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let slot = if hwnd >= HELPER_BASE {
        p.helper_windows
            .get_mut((hwnd - HELPER_BASE) as usize)
            .and_then(Option::as_mut)
            .map(|w| &mut w.pointers)
    } else {
        p.ui.windows
            .iter_mut()
            .find(|w| w.shm as u64 == hwnd && hwnd != 0 && !w.close_sent && w.quit.is_none())
            .map(|w| &mut w.pointers)
    }
    .ok_or(1400u32)?;
    *slot = Some(Watch {
        seen: devices(),
        _notify_range: range,
    });
    p.ui.pointer_watched = true;
    Ok(1)
}

pub(super) fn poll(pd: u64, ptr: u64) -> Option<u64> {
    let owner = scheduler::current_tid();
    let current = devices();
    let mut table = WXE_PROCESSES.lock();
    let p = table.iter_mut().find(|p| p.pd == pd)?;
    let windows =
        p.ui.windows
            .iter_mut()
            .filter(|w| w.owner == owner && !w.close_sent && w.quit.is_none())
            .map(|w| (w.shm, &mut w.pointers));
    let helpers = p
        .helper_windows
        .iter_mut()
        .enumerate()
        .filter_map(|(index, slot)| {
            let w = slot.as_mut().filter(|w| w.owner == owner)?;
            Some((HELPER_BASE as u32 + index as u32, &mut w.pointers))
        });
    let (hwnd, (change, device)) = windows
        .chain(helpers)
        .find_map(|(hwnd, watch)| Some((hwnd, watch.as_mut()?.next(current)?)))?;
    drop(table);
    Some(copy_message(ptr, hwnd, 0x0238, change, device))
}
