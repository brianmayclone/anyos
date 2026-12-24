//! References of the DLLs a PE32 program loads at run time. The last
//! `FreeLibrary` lets the runtime detach the DLL in user mode and then take
//! its image away, so that a later `LoadLibrary` starts with fresh data.
use super::{current_process_pd, threads, WxeProcessModule, WxeProcessState, WXE_PROCESSES};
use crate::memory::address::PhysAddr;
use alloc::string::String;

pub(super) const SERVICE: u32 = 0x0323;
const RETAIN: u64 = 0;
const PIN: u64 = 1;
const RELEASE: u64 = 2;
const UNLOAD: u64 = 3;

const UNKNOWN: u64 = 0;
const LOADED: u64 = 1;
const LAST: u64 = 2;

pub(super) fn call(base: u64, operation: u64) -> u64 {
    let Some(pd) = current_process_pd() else { return UNKNOWN };
    if operation == UNLOAD {
        return unload(pd, base);
    }
    let mut table = WXE_PROCESSES.lock();
    let Some(module) = table.iter_mut().find(|p| p.pd == pd && p.pe32_imports.is_some())
        .and_then(|p| p.modules.iter_mut().find(|m| m.base == base && !m.name.is_empty()))
    else { return UNKNOWN };
    match operation {
        RETAIN => module.explicit_refs = module.explicit_refs.saturating_add(1),
        PIN => module.pinned = true,
        RELEASE => {
            module.explicit_refs = module.explicit_refs.saturating_sub(1);
            if module.explicit_refs == 0 && !module.pinned {
                return LAST;
            }
        }
        _ => return UNKNOWN,
    }
    LOADED
}

/// Frees the image. The slot stays in the list, because the position of a
/// module numbers its static TLS. `vacant` hands it to the next DLL.
fn unload(pd: u64, base: u64) -> u64 {
    let Some(loader) = threads::loader(pd) else { return UNKNOWN };
    let _guard = loader.lock();
    let size = {
        let mut table = WXE_PROCESSES.lock();
        let Some(process) = table.iter_mut().find(|p| p.pd == pd && p.pe32_imports.is_some())
        else { return UNKNOWN };
        let Some(module) = process.modules.iter_mut()
            .find(|m| m.base == base && !m.name.is_empty() && !m.pinned && m.explicit_refs == 0)
        else { return UNKNOWN };
        let size = u64::from(module.size).next_multiple_of(crate::memory::FRAME_SIZE as u64);
        *module = WxeProcessModule {
            explicit_refs: 0, pinned: false, path: String::new(), size: 0, name: String::new(), base: 0,
        };
        process.workers.modules.retain(|m| m.base != base);
        size
    };
    let freed = crate::syscall::handlers::discard_process_pages(base, base + size);
    crate::memory::vma::free_region64(PhysAddr::new(pd), base, size);
    crate::task::scheduler::adjust_current_user_pages(-freed);
    crate::serial_verbose_println!("wxe pe32: unloaded {:#x}, {} pages", base, freed);
    LOADED
}

/// Position for the next DLL: that of an unloaded one, or the end.
pub(super) fn vacant(process: &WxeProcessState) -> usize {
    process.modules.iter().position(|m| m.base == 0).unwrap_or(process.modules.len())
}

/// Adds a mapped DLL. DLLs that it imports can no longer be unloaded, and
/// neither can one with static TLS or one of the system folder.
pub(super) fn publish(process: &mut WxeProcessState, module: WxeProcessModule, imports: &[String]) {
    for used in process.modules.iter_mut().filter(|m| imports.contains(&m.name)) {
        used.pinned = true;
    }
    match vacant(process) {
        at if at < process.modules.len() => process.modules[at] = module,
        _ => process.modules.push(module),
    }
}
