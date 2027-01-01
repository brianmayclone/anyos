// SPDX-License-Identifier: MIT
//! Which process a Windows program is, and which Windows program has started it.
use super::{current_process_pd, WXE_PROCESSES};

pub(crate) fn bind_process_identity(pd: u64, pid: u32, uid: u16, console: bool, boost: i8) {
    let own = current_process_pd();
    let mut table = WXE_PROCESSES.lock();
    let creator = table.iter().find(|p| Some(p.pd) == own).and_then(|p| p.identity).map(|i| i.0);
    if let Some(process) = table.iter_mut().find(|p| p.pd == pd) {
        process.boost = boost;
        process.ui.input_idle |= console;
        process.identity = Some((pid, uid));
        process.creator = creator;
        process.handles.status.uid.store(u32::from(uid), core::sync::atomic::Ordering::Relaxed);
        process.handles.status.wow64
            .store(process.pe32_imports.is_some(), core::sync::atomic::Ordering::Relaxed);
    }
}

/// First thread of the Windows program that has started the calling one. It may
/// have ended, but no other program gets its number.
pub(super) fn creator() -> Option<u32> {
    let own = current_process_pd()?;
    WXE_PROCESSES.lock().iter().find(|p| p.pd == own)?.creator
}

/// Whether the calling program is the one with this first thread, or was started by it.
pub(crate) fn is_or_was_started_by(first: u32) -> bool {
    let own = current_process_pd();
    WXE_PROCESSES.lock().iter().find(|p| Some(p.pd) == own)
        .is_some_and(|p| p.creator == Some(first) || p.identity.is_some_and(|i| i.0 == first))
}
