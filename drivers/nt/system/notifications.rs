// SPDX-License-Identifier: MIT
//! Lifetime of shutdown and process notification registrations in one NT
//! driver domain. No driver code is invoked here. nt::leaving has no shutdown
//! IRP path, and process lifetime changes do not run inside the driver gate.
use super::{context, INVALID, NO_MEMORY, OK};
use alloc::vec::Vec;

const BAD_STATE: u32 = 0xc000_0184;
const MAX_PROCESS: usize = 64;

#[derive(Default)]
pub(crate) struct Table {
    closed: bool,
    shutdown: Vec<u64>,
    processes: Vec<u64>,
}

impl Table {
    pub(crate) fn end(&mut self) {
        *self = Self { closed: true, ..Self::default() };
    }

    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.shutdown.len(), self.processes.len())
    }
}

fn update(value: u64, change: impl FnOnce(&mut Table) -> u32) -> u32 {
    if context::irql() != 0 { return BAD_STATE; }
    if value == 0 { return INVALID; }
    let Some(domain) = context::domain() else { return BAD_STATE };
    let mut table = domain.registrations.lock();
    if table.closed || domain.dead() { return BAD_STATE; }
    change(&mut table)
}

fn insert(list: &mut Vec<u64>, value: u64) -> u32 {
    if list.contains(&value) { return INVALID; }
    if list.try_reserve(1).is_err() { return NO_MEMORY; }
    list.push(value);
    OK
}

extern "win64" fn shutdown(device: u64) -> u32 {
    update(device, |table| insert(&mut table.shutdown, device))
}

// Device deletion also retires the address, even at elevated IRQL.
pub(crate) fn forget(device: u64) {
    if let Some(domain) = context::domain() {
        domain.registrations.lock().shutdown.retain(|&d| d != device);
    }
}

extern "win64" fn unregister(device: u64) {
    forget(device);
}

extern "win64" fn process(routine: u64, remove: u8) -> u32 {
    update(routine, |table| {
        let list = &mut table.processes;
        if remove != 0 {
            let Some(i) = list.iter().position(|&r| r == routine) else { return INVALID };
            list.remove(i);
            OK
        } else if list.len() >= MAX_PROCESS {
            INVALID
        } else {
            insert(list, routine)
        }
    })
}

pub(super) fn find(name: &str) -> Option<u64> {
    let entry = match name {
        "IoRegisterShutdownNotification" => shutdown as *const (),
        "IoUnregisterShutdownNotification" => unregister as *const (),
        "PsSetCreateProcessNotifyRoutineEx" => process as *const (),
        _ => return None,
    };
    Some(entry as u64)
}
