//! Files that a Windows program wanted moved or deleted at the next start of
//! the system, such as the uninstaller that cannot delete itself. The list is
//! in the registry (`win32/delayed_move.c`), and `services.exe /moves` works
//! through it (`win32/pending_moves.c`). It has only the rights of an approved
//! installation, never those of root.
use crate::{config::WxeConfig, registry_store as store};
use anyos_std::{log_warn, process, sys};

const LIST: &str = "800000026/KSYSTEM/KCurrentControlSet/KControl/KSession~0020Manager/VPendingFileRenameOperations";
/// Windows programs wait for this at the start of the system.
const LONGEST: u32 = 60_000;

/// Once for each start, before a Windows program can run. Without a list this
/// starts no program.
pub fn carry_out(config: &WxeConfig) {
    if !store::exists(&config.drive_c, LIST) {
        return;
    }
    let tid = process::wxe_spawn_service(&alloc::format!("{}/services.exe", config.system32()), "/moves");
    if tid == 0 || tid == u32::MAX {
        log_warn!("wxe: files of the last installation are deleted at the next start");
        return;
    }
    let started = sys::uptime_ms();
    while process::try_waitpid(tid) == process::STILL_RUNNING {
        if sys::uptime_ms().wrapping_sub(started) > LONGEST {
            log_warn!("wxe: deleting files of the last installation takes long");
            process::detach(tid);
            return;
        }
        process::sleep(10);
    }
}
