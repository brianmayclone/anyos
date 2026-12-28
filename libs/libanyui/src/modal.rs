//! Which windows take no input while a dialog is open.

use alloc::vec::Vec;

/// A modal dialog and the window that it blocks.
pub(crate) struct ModalEntry {
    /// The window of the dialog, 0 for a dialog inside its owner.
    pub modal_win_id: u32,
    pub owner_win_id: u32,
    /// The control that covers the owner, 0 for a dialog with a window.
    pub overlay_id: u32,
}

/// Whether a window gets no input. Otherwise only the newest dialog takes it,
/// with `owners_only` every window that no dialog belongs to.
pub(crate) fn blocks(stack: &Vec<ModalEntry>, owners_only: bool, window: u32) -> bool {
    if owners_only {
        return stack.iter().any(|m| m.modal_win_id != 0 && m.owner_win_id == window);
    }
    match stack.last() {
        Some(m) if m.modal_win_id != 0 => window != m.modal_win_id,
        // The control in the owner catches the clicks there.
        Some(m) if m.overlay_id != 0 => window != m.owner_win_id,
        _ => false,
    }
}
