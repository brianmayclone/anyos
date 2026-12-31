//! Tells the compositor where the icons of the running programs are, so that
//! their windows go there when they are minimized.

use alloc::vec::Vec;

use anyos_std::process;

use crate::{render, DockApp};

const CMD_SET_DOCK_SLOT: u32 = 0x104D;

/// Send the places, only after a change.
pub(crate) fn announce(a: &mut DockApp) {
    let count = a.items.len();
    let mut slots = Vec::new();
    for (index, item) in a.items.iter().enumerate() {
        let (along, _) = render::slot_centre(index, count, a.screen_width, a.screen_height);
        slots.extend(item.owners().map(|tid| (tid, along.max(0) as u32)));
    }
    if slots == a.slots {
        return;
    }
    let pid = process::getpid();
    for (tid, along) in core::iter::once(&(0, 0)).chain(&slots) {
        anyos_std::ipc::evt_chan_emit(a.compositor_chan, &[CMD_SET_DOCK_SLOT, pid, *tid, *along, 0]);
    }
    a.slots = slots;
}
