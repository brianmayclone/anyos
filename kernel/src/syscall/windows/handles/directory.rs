// SPDX-License-Identifier: MIT
//! Process-cached directory of local WXE object names. A directory is a
//! namespace identity, never a VFS descriptor or a synchronisation object.
use super::*;

/// Like a Local\ name, the directory belongs to one account. Its display
/// name uses the process session, not the UID or a thread being impersonated.
/// There is no grant to create or open a named object on somebody's behalf.
pub(super) fn cached() -> u64 {
    let Some(pd) = current_process_pd() else { return fail(6) };
    let tag = base();
    let result = {
        let mut table = WXE_PROCESSES.lock();
        table.iter_mut().find(|p| p.pd == pd).and_then(|process| {
            let uid = process.identity?.1;
            let session = process.session;
            let slots = &mut process.handles.slots;
            // None marks the borrowed handle. Copies have Some(false).
            // Checking and inserting under one lock also covers slot reuse
            // after a caller accidentally closes the original.
            if let Some(i) = slots.iter().position(|slot| matches!(slot,
                Some(Slot { object: Object::NamedDirectory { .. }, inherit: None })
            )) {
                return Some(i);
            }
            let object = Object::NamedDirectory { uid, session };
            insert(slots, Slot { object, inherit: None }, MAX_SLOTS)
        })
    };
    result.map_or_else(|| fail(4), |i| slot_handle(tag, i))
}
