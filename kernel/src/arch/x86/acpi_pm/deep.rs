// SPDX-License-Identifier: MIT
//! Suspend to RAM on the power worker: what the firmware needs before and
//! after, and whether this computer may do it at all.
use crate::{
    arch::x86::{s3, smp, virt},
    drivers::suspend::Set,
    fs::vfs,
    memory::{address::PhysAddr, physmap},
    task::scheduler::affinity,
};
use alloc::string::String;

extern "C" {
    fn anyos_sleep_supported(state: u32) -> u32;
    fn anyos_sleep_prepare(state: u32) -> u32;
    fn anyos_sleep_end(state: u32);
}

/// Holds the version and one mark per sleep that has not ended. A computer
/// that did not wake twice uses the lighter sleep until the next version.
const UNFINISHED: &str = "/System/sleep.unfinished";
const VERSION: &[u8] = match option_env!("ANYOS_VERSION") {
    Some(v) => v.as_bytes(),
    None => b"0",
};
const TRIES: usize = 2;

fn unfinished() -> usize {
    let mine = VERSION;
    vfs::read_file_to_vec(UNFINISHED)
        .ok()
        .and_then(|d| d.strip_prefix(mine).map(|rest| rest.len()))
        .unwrap_or(0)
}
fn mark(count: usize) {
    let _internal = vfs::enter::Internal::begin();
    let _ = vfs::delete(UNFINISHED);
    if count > 0 {
        if let Ok(fd) = vfs::open(UNFINISHED, crate::fs::file::FileFlags::CREATE_WRITE) {
            let _ = vfs::write(fd, VERSION);
            let _ = vfs::write(fd, &b"xxxx"[..count.min(4)]);
            let _ = vfs::close(fd);
        }
    }
    vfs::sync_all();
}

/// Tell the firmware where the first CPU goes on, in real mode.
fn set_waking_vector(address: u32) -> bool {
    let Some(fadt) = super::table(b"FACP", 0) else { return false };
    let long = |o: usize| fadt.get(o..o + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    let phys = match long(132) {
        0 => fadt.get(36..40).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as u64),
        wide => wide,
    };
    if phys == 0 || phys & 63 != 0 || phys + 64 > physmap::limit() {
        return false;
    }
    let facs = physmap::phys_to_virt_or_identity(PhysAddr::new(phys));
    unsafe {
        if core::slice::from_raw_parts(facs, 4) != b"FACS" {
            return false;
        }
        facs.add(12).cast::<u32>().write_volatile(address);
        // A 64-bit vector would come first and be called in another mode.
        if facs.add(4).cast::<u32>().read_volatile() >= 32 {
            facs.add(24).cast::<u64>().write_volatile(0);
        }
    }
    true
}

fn devices() -> Result<Set, String> {
    if unsafe { anyos_sleep_supported(3) } == 0 {
        return Err("the firmware does not offer it".into());
    }
    if virt::in_use() {
        return Err("a virtual machine is running".into());
    }
    if unfinished() >= TRIES {
        return Err("the computer did not wake from it".into());
    }
    Set::collect()
}

/// False if the computer has to rest with its devices on.
pub(super) fn sleep() -> bool {
    let set = match devices() {
        Ok(set) => set,
        Err(why) => {
            crate::serial_println!("[sleep] devices stay on: {}", why);
            return false;
        }
    };
    if super::sleep::woken() {
        return false;
    }
    let tries = unfinished();
    mark(tries + 1);
    set.early();
    let home = smp::current_cpu_id();
    let mask = affinity::move_worker(1);
    let mut slept = false;
    let mut problem = "";
    if super::sleep::woken() {
        problem = "it was woken before";
    } else if !smp::is_bsp() {
        problem = "the first CPU is not free";
    } else if !set_waking_vector(smp::wake_address()) {
        problem = "the firmware takes no address to wake at";
    } else {
        unsafe {
            if anyos_sleep_prepare(3) == 0 {
                problem = "the firmware refused";
            } else if super::sleep::woken() {
                problem = "it was woken while the firmware prepared";
            } else {
                slept = s3::enter(&set);
                if !slept {
                    problem = if super::sleep::called() { "it was woken at the last moment" } else { "the hardware went on" };
                }
            }
            anyos_sleep_end(3);
        }
    }
    // Always, or the devices that `early` took would stay unusable.
    set.late();
    affinity::move_worker(1 << home);
    affinity::move_worker(mask);
    mark(if slept { 0 } else { tries });
    if !slept {
        crate::serial_println!("[sleep] no suspend to RAM: {}", problem);
    }
    slept
}
