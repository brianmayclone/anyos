//! RadioGroup — container that manages mutual exclusion of RadioButton children.
//!
//! Mouse and keyboard dispatch update siblings before invoking callbacks.
//! Ungrouped buttons keep their independent state.

use crate::control::{
    find_idx, ChildLayout, Control, ControlBase, ControlId, ControlKind, Orientation,
};
use alloc::boxed::Box;
use alloc::vec::Vec;

pub struct RadioGroup {
    pub(crate) base: ControlBase,
    pub(crate) orientation: Orientation,
}

impl RadioGroup {
    pub fn new(base: ControlBase) -> Self {
        Self {
            base,
            orientation: Orientation::Vertical,
        }
    }
}

/// Synchronize the direct children without a process-wide event queue.
/// Return the group id only when its selection has actually changed.
pub(crate) fn select(controls: &mut [Box<dyn Control>], index: usize) -> Option<ControlId> {
    let button = controls.get(index)?;
    if button.kind() != ControlKind::RadioButton || button.base().state == 0 {
        return None;
    }
    let parent = button.base().parent;
    let selected = button.id();
    let gi = find_idx(controls, parent)?;
    if controls[gi].kind() != ControlKind::RadioGroup {
        return None;
    }
    let position = controls[gi]
        .base()
        .children
        .iter()
        .position(|&id| id == selected)? as u32;
    let mut changed = controls[gi].base().state != position;
    for child in controls.iter_mut() {
        if child.kind() == ControlKind::RadioButton
            && child.base().parent == parent
            && child.id() != selected
            && child.base().state != 0
        {
            child.set_state(0);
            changed = true;
        }
    }
    controls[gi].set_state(position);
    changed.then_some(parent)
}

impl Control for RadioGroup {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::RadioGroup
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        // Transparent container — only renders background if color is set
        if self.base.color != 0 {
            let b = self.base();
            let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
            crate::draw::fill_rect(surface, p.x, p.y, p.w, p.h, self.base.color);
        }
    }

    fn layout_children(&self, controls: &[Box<dyn Control>]) -> Option<Vec<ChildLayout>> {
        let pad = &self.base.padding;
        let mut cursor_x = pad.left;
        let mut cursor_y = pad.top;
        let mut result = Vec::new();

        for &child_id in &self.base.children {
            let ci = match find_idx(controls, child_id) {
                Some(i) => i,
                None => continue,
            };
            if !controls[ci].base().visible {
                continue;
            }

            let m = controls[ci].base().margin;
            result.push(ChildLayout {
                id: child_id,
                x: cursor_x + m.left,
                y: cursor_y + m.top,
                w: None,
                h: None,
            });
            match self.orientation {
                Orientation::Vertical => {
                    cursor_y += controls[ci].base().h as i32 + m.top + m.bottom
                }
                Orientation::Horizontal => {
                    cursor_x += controls[ci].base().w as i32 + m.left + m.right
                }
            }
        }
        Some(result)
    }
}
