//! A single private native renderer per PE process. Only a transport is
//! mapped into the PE. GPU context, device submissions and handle lookups
//! remain in the native host, independent of temporary WGL probe windows.
use super::*;
use libwxeui::virgl::{Transport, READY};

pub(super) fn open(pd: u64) -> Option<u64> {
    if desktop(pd, |d| core::mem::replace(&mut d.virgl_started, true))? {
        return None;
    }
    let owner = scheduler::current_tid();
    let size = core::mem::size_of::<Transport>();
    let region =
        shm::create_with_close_flag(size, owner, core::mem::offset_of!(Transport, status))?;
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return None;
    }
    let args = alloc::format!("wxeui virgl {region} {owner}");
    if let Ok(host) =
        crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
    {
        for _ in 0..400 {
            if !helpers::is_user_range_accessible(address, 4) {
                break;
            }
            let status = unsafe { &*(address as *const core::sync::atomic::AtomicU32) };
            match status.load(Ordering::Acquire) {
                READY => return Some(address),
                0 if scheduler::try_waitpid(host) == u32::MAX - 1 => {
                    crate::syscall::handlers::sys_sleep(5);
                }
                _ => break,
            }
        }
    }
    shm::unmap_from_current(region);
    shm::destroy(region, owner);
    None
}
