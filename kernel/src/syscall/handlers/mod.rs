//! Syscall handler implementations, organized by category.
//!
//! Each submodule groups related syscall handlers. All `pub fn sys_*` functions
//! are re-exported so that `super::handlers::sys_*` continues to resolve
//! unchanged from `syscall/mod.rs`.

#[cfg(target_arch = "x86_64")]
pub(crate) mod capture;
pub(crate) mod commands;
mod debug;
pub(crate) mod accounts;
pub(crate) mod print;
pub(crate) mod authorization;
mod device;
mod disk;
pub(crate) mod display;
pub(crate) mod driver_visit;
mod file_versions;
mod filesystem;
pub(crate) mod helpers;
pub(crate) mod io;
mod ipc;
mod last_sync;
#[cfg(target_arch = "x86_64")]
mod monitor;
pub(crate) mod net;
mod platform;
mod process;
#[cfg(target_arch = "x86_64")]
mod screen_grants;
mod security;
mod signal;
mod system;

pub use debug::*;
pub use device::*;
pub use disk::*;
pub use display::*;
pub use file_versions::sys_file_versions;
pub use filesystem::*;
pub use io::*;
pub use ipc::*;
#[cfg(target_arch = "x86_64")]
pub use monitor::*;
pub use net::*;
pub use platform::*;
pub use process::*;
pub use security::*;
pub use signal::*;
pub use system::*;

// =========================================================================
// Shared compositor state
// =========================================================================
// These statics are accessed from both `display` (registration, is_compositor
// guard) and `ipc` (wake_compositor_if_blocked). They live here so both
// submodules can reference them via `super::`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// TID of the registered compositor process. 0 = none registered.
pub(crate) static COMPOSITOR_TID: AtomicU32 = AtomicU32::new(0);

/// When the last desktop ended, in milliseconds since the start. 0 = never.
pub(crate) static DESKTOP_GONE_MS: AtomicU64 = AtomicU64::new(0);

/// Page directory (CR3) of the registered compositor. 0 = none.
/// Used to identify compositor child threads (render thread etc.)
/// that share the same address space.
pub(crate) static COMPOSITOR_PD: AtomicU64 = AtomicU64::new(0);

/// Page directory (CR3) of the registered display-layout owner
/// (typically `displayd`). 0 = none registered. Used by
/// SYS_DISPLAY_SET_LAYOUT to allow displayd — which is in a separate
/// process from the compositor — to push atomic layout updates
/// (driven by display.conf, hot-plug, vdagent monitors-config, etc.).
/// First-caller-wins, same registration semantics as the compositor.
pub(crate) static DISPLAY_OWNER_PD: AtomicU64 = AtomicU64::new(0);

/// The last thread left this address space. The next desktop may take the
/// screen, and a reused page directory is no longer mistaken for the old one.
pub(crate) fn release_screen(pd: u64) {
    #[cfg(target_arch = "x86_64")]
    {
        screen_grants::space_ended(pd);
        if COMPOSITOR_PD.load(Ordering::SeqCst) == pd {
            screen_grants::revoke_all();
        }
    }
    let _ = DISPLAY_OWNER_PD.compare_exchange(pd, 0, Ordering::SeqCst, Ordering::SeqCst);
    if COMPOSITOR_PD.compare_exchange(pd, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        #[cfg(target_arch = "x86_64")]
        DESKTOP_GONE_MS.store(crate::arch::x86::pit::real_ms_since_boot(), Ordering::SeqCst);
        COMPOSITOR_TID.store(0, Ordering::SeqCst);
    }
}

/// Check if the current thread belongs to the compositor process.
/// Returns true if the calling thread is the compositor's management thread
/// OR any child thread sharing the same page directory (e.g. render thread).
///
/// Lock-free: reads CR3 directly instead of acquiring the SCHEDULER lock.
/// This is critical because the render thread calls GPU commands at 60Hz
/// and each call checks is_compositor() — lock contention would be severe.
pub(crate) fn is_compositor() -> bool {
    let comp_pd = COMPOSITOR_PD.load(Ordering::Relaxed);
    comp_pd != 0 && current_space() == comp_pd
}

/// Somebody draws the desktop.
pub(crate) fn has_compositor() -> bool {
    COMPOSITOR_PD.load(Ordering::Relaxed) != 0
}

/// The address space of the caller, without the scheduler's lock.
pub(super) fn current_space() -> u64 {
    let table: u64;
    unsafe {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov {}, cr3", out(reg) table);
        #[cfg(target_arch = "aarch64")]
        core::arch::asm!("mrs {}, ttbr0_el1", out(reg) table);
    }
    // The low bits are flags or the number of the space in the TLB.
    table & !0xFFF
}

/// True when the calling thread runs in the display-layout-owner
/// process (typically `displayd`) — i.e. is allowed to atomically
/// apply OutputLayouts via SYS_DISPLAY_SET_LAYOUT.
///
/// Same lock-free CR3-comparison trick as `is_compositor()`. Returns
/// false when no owner is registered, in which case only the
/// compositor itself can apply layouts.
pub(super) fn is_display_owner() -> bool {
    let owner_pd = DISPLAY_OWNER_PD.load(Ordering::Relaxed);
    if owner_pd == 0 {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let current_cr3: u64;
        unsafe {
            core::arch::asm!("mov {}, cr3", out(reg) current_cr3);
        }
        return (current_cr3 & !0xFFF) == owner_pd;
    }
    #[cfg(target_arch = "aarch64")]
    {
        let ttbr0: u64;
        unsafe {
            core::arch::asm!("mrs {}, ttbr0_el1", out(reg) ttbr0);
        }
        return (ttbr0 & !0xFFF) == owner_pd;
    }
    #[allow(unreachable_code)]
    false
}
