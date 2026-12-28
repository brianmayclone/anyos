//! The keys F1 to F12 that windows get.

use crate::desktop::Desktop;
use crate::desktop::window::{WIN_FLAG_NOT_RESIZABLE, WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE};

impl Desktop {
    /// Assign the next free F-key shortcut slot (F1..F12) to a window.
    /// Only non-borderless IPC windows that the Dock lists get a slot.
    pub(crate) fn assign_fkey_slot(&mut self, win_id: u32) {
        let idx = match self.windows.iter().position(|w| w.id == win_id) {
            Some(i) => i,
            None => return,
        };
        // Only decorated (non-borderless) IPC windows get shortcuts.
        // Skip modal windows (dialogs) — they belong to their owner.
        if self.windows[idx].is_borderless() || self.windows[idx].owner_tid == 0 {
            return;
        }
        if self.windows[idx].modal_owner != 0 {
            return;
        }
        // A window that the Dock does not list is a tool or a hidden helper.
        // A key must not bring the latter to the screen.
        if !self.windows[idx].listed_in_dock() {
            return;
        }
        // Skip dialog-like windows (not resizable + no minimize + no maximize)
        let f = self.windows[idx].flags;
        if f & WIN_FLAG_NOT_RESIZABLE != 0
            && f & WIN_FLAG_NO_MINIMIZE != 0
            && f & WIN_FLAG_NO_MAXIMIZE != 0
        {
            return;
        }
        // Find first free slot
        for slot in 0..12u8 {
            if self.fkey_slots[slot as usize] == 0 {
                self.fkey_slots[slot as usize] = win_id;
                self.windows[idx].shortcut_slot = slot + 1; // 1-based
                return;
            }
        }
        // All 12 slots occupied — no shortcut assigned
    }

    /// Release the F-key slot for a window and reassign it to a window without one.
    pub(crate) fn release_fkey_slot(&mut self, win_id: u32) {
        // Find and clear the slot
        let mut freed_slot: Option<u8> = None;
        for slot in 0..12u8 {
            if self.fkey_slots[slot as usize] == win_id {
                self.fkey_slots[slot as usize] = 0;
                freed_slot = Some(slot);
                break;
            }
        }
        // Clear on the window itself (in case it's still in the list)
        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
            self.windows[idx].shortcut_slot = 0;
        }
        // Reassign the freed slot to the first unassigned non-borderless window
        // (exclude the window being destroyed — it's still in the list at this point)
        if let Some(slot) = freed_slot {
            let candidate = self
                .windows
                .iter()
                .find(|w| {
                    w.id != win_id && w.shortcut_slot == 0 && !w.is_borderless() && w.listed_in_dock()
                        && w.modal_owner == 0
                })
                .map(|w| w.id);
            if let Some(cand_id) = candidate {
                self.fkey_slots[slot as usize] = cand_id;
                if let Some(idx) = self.windows.iter().position(|w| w.id == cand_id) {
                    self.windows[idx].shortcut_slot = slot + 1;
                    self.render_titlebar(cand_id);
                }
            }
        }
    }
}
