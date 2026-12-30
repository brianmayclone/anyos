// SPDX-License-Identifier: MIT
//! Disable Slot outlives the thread that requested it. Retire a slot only at
//! points where no caller holds a slot index across the change to the vector.
use super::*;

impl XhciController {
    /// The caller owns the transfer buffer and may reuse it immediately
    /// after return. Disable the slot before abandoning a timed out TD.
    pub(super) fn disable(&mut self, idx: usize) {
        let id = self.slots[idx].id;
        self.slots[idx].addr = 0;
        if self.command(TRB_DISABLE_SLOT, id, 0) == Ok(id) {
            self.dcbaa.put64(id as usize * 8, 0);
            self.slots.swap_remove(idx);
        } else {
            self.switch_off("Disable Slot failed");
        }
    }

    /// Called under the controller lock while the attachment is still visible.
    pub(super) fn begin_disable(&mut self, idx: usize) -> ResultHC<()> {
        let id = self.slots[idx].id;
        self.slots[idx].addr = 0;
        // The slot owns this ticket. The thread reaper must never consume it.
        let Ok(ticket) = self.send(u32::from(id) << 24 | TRB_DISABLE_SLOT << 10, 0, 0) else {
            self.switch_off("Disable Slot submission failed");
            return Err(HALTED);
        };
        self.slots[idx].disabling = Some((ticket, talk::Wait::new()));
        Ok(())
    }

    pub(super) fn pending_disable(&mut self, attachment: u64) -> ResultHC<bool> {
        self.collect_disabled()?;
        Ok(self.slots.iter().any(|s| s.attachment == attachment && s.disabling.is_some()))
    }

    /// The caller, a port poll or a new attachment can collect the answer.
    /// The event handler itself may be inside a transfer using a slot index.
    pub(super) fn collect_disabled(&mut self) -> ResultHC<()> {
        for idx in (0..self.slots.len()).rev() {
            let Some((ticket, wait)) = self.slots[idx].disabling.as_mut() else { continue };
            if !self.commands.answered(*ticket) {
                if wait.polled(talk::COMMAND_MS) {
                    *wait = talk::Wait::new();
                    self.take_back(talk::COMMAND_MS);
                    if self.halted {
                        return Err(HALTED);
                    }
                }
                continue;
            }
            let answer = self.commands.finish(*ticket);
            let id = self.slots[idx].id;
            if !answer.is_some_and(|a| a.code == CC_SUCCESS && a.slot == id) {
                self.switch_off("Disable Slot failed");
                return Err(HALTED);
            }
            self.dcbaa.put64(id as usize * 8, 0);
            self.slots.swap_remove(idx);
        }
        Ok(())
    }
}
