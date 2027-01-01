//! System event handling for the compositor.

use anyos_std::ipc;

use crate::config;
use crate::ipc_protocol;
use crate::render::{acquire_lock, desktop_ref, release_lock};

use super::ipc::emit_to_registered_apps;

#[path = "input_budget.rs"]
mod input_budget;

/// Whether there was work, whether more is waiting, and whether a program ended.
pub(crate) fn handle_system_events(_compositor_channel: u32, sys_sub: u32) -> (bool, bool, bool) {
    let mut ended = false;
    let mut sys_buf = [0u32; 5];
    let (worked, more) = input_budget::drain(
        || {
            if !ipc::evt_sys_poll(sys_sub, &mut sys_buf) {
                return false;
            }
            acquire_lock();
            let desktop = unsafe { desktop_ref() };
            if sys_buf[0] == 0x0021 {
                ended = true;
                let exited_tid = sys_buf[1];
                desktop.on_process_exit(exited_tid);

                release_lock();
                emit_to_registered_apps(&[ipc_protocol::EVT_WINDOW_CLOSED, exited_tid, 0, 0, 0]);
            } else if sys_buf[0] == 0x0040 && sys_buf[3] == 0 {
                // Direct legacy mode switch. Layout-managed changes are
                // persisted by displayd and remapped with their scale event.
                let new_w = sys_buf[1];
                let new_h = sys_buf[2];
                if sys_buf[4] != 0 {
                    desktop.handle_new_card();
                    release_lock();
                    return true;
                }
                desktop.handle_resolution_change();
                release_lock();
                config::save_resolution(new_w, new_h);
            } else {
                release_lock();
            }
            true
        },
        anyos_std::sys::uptime_ms,
    );
    (worked, more, ended)
}
