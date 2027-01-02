//! Children that are shown in another window than their own, and what the
//! kernel needs to know about the windows around a child.
use super::*;

impl Controls {
    /// A child that is shown in another window lies on that one. The picture of
    /// its own hidden window says nothing about the background, so this is the
    /// color that Windows gives to a dialog.
    pub fn set_loan(&mut self, lent: bool) {
        self.loan_color = lent.then(|| libwxeui::fixed_colors::fixed_color(15)).flatten();
        self.labels_changed = true;
        if let Some(color) = self.loan_color {
            self.match_contrast(self.parent, |_, _| Some(color));
        }
    }

    /// Tell who asks from outside which children lie in a hidden window.
    pub(super) fn publish_covered(&self, surface: &Surface) {
        for ch in &self.children {
            let (mut up, mut covered) = (ch.parent, false);
            for _ in 0..CONTROL_LIMIT {
                let Some(around) = self.children.iter().find(|c| c.hwnd == up) else { break };
                covered |= !around.visible;
                up = around.parent;
            }
            surface.publish_covered(ch.hwnd, covered);
        }
    }

    // A reparented child may be older than its parent.
    pub(super) fn subtree(&self, hwnd: u32) -> [bool; CONTROL_LIMIT as usize] {
        let mut affected = [false; CONTROL_LIMIT as usize];
        let Some(slot) = affected.get_mut(hwnd.wrapping_sub(self.control_base) as usize) else {
            return affected;
        };
        *slot = true;
        loop {
            let mut changed = false;
            for child in &self.children {
                let slot = (child.hwnd - self.control_base) as usize;
                let parent = child.parent.wrapping_sub(self.control_base) as usize;
                if !affected[slot] && affected.get(parent) == Some(&true) {
                    affected[slot] = true;
                    changed = true;
                }
            }
            if !changed { break; }
        }
        affected
    }
}
