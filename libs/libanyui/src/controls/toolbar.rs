//! Toolbar — horizontal bar that lays out children left-to-right with spacing.
//!
//! Reserve space for editable fields, and expose actions that no longer fit
//! in a transient context menu. The application still owns each action.

use crate::control::{self, ControlId, EventResponse};
use crate::control::{find_idx, ChildLayout, Control, ControlBase, ControlKind};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;
mod fit;
use fit::{Role, Slot};

#[derive(Default)]
struct Layout {
    // (child, requested width, last assigned width). Keep application
    // measurements separate from widths allocated by this toolbar.
    sized: Vec<(ControlId, u32, u32)>,
    // Zero entries represent group dividers, never callback targets.
    menu: Vec<ControlId>,
}

/// Absolute minimum toolbar height in pixels.
const MIN_HEIGHT: u32 = 36;

pub struct Toolbar {
    pub(crate) base: ControlBase,
    /// Horizontal gap between children (pixels). Default: 4.
    pub spacing: u32,
    layout: RefCell<Layout>,
    hot: bool,
}

impl Toolbar {
    fn has_more(&self) -> bool {
        !self.base.children.is_empty() && !self.layout.borrow().menu.is_empty()
    }

    fn more_x(&self) -> i32 {
        (self.base.w as i32 - self.base.padding.right - fit::MORE as i32).max(0)
    }

    pub(crate) fn hits_more(&self, x: i32) -> bool {
        self.has_more() && x >= self.more_x()
    }

    pub fn new(base: ControlBase) -> Self {
        let mut tb = Self {
            base,
            spacing: 4,
            layout: Default::default(),
            hot: false,
        };
        // Enforce minimum height at creation time
        if tb.base.h < MIN_HEIGHT {
            tb.base.h = MIN_HEIGHT;
        }
        tb
    }
}

impl Control for Toolbar {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Toolbar
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);

        // Background
        crate::draw::fill_rect(surface, x, y, w, h, crate::theme::colors().toolbar_bg);

        // 1px bottom border (separator color from theme)
        let sep_color = crate::theme::colors().separator;
        crate::draw::fill_rect(surface, x, y + h as i32 - 1, w, 1, sep_color);
        if self.has_more() {
            let tc = crate::theme::colors();
            let start = x + crate::theme::scale_i32(self.more_x());
            let bw = crate::theme::scale(fit::MORE).min(w);
            let bh = crate::theme::scale(28).min(h);
            let top = y + ((h - bh) / 2) as i32;
            if self.hot || b.focused {
                crate::draw::fill_rounded_rect(
                    surface,
                    start,
                    top,
                    bw,
                    bh,
                    crate::theme::scale(7),
                    tc.control_hover,
                );
            }
            let ink = if b.disabled {
                tc.text_disabled
            } else {
                tc.text
            };
            let cx = start + bw as i32 / 2;
            let cy = top + bh as i32 / 2;
            let delta = crate::theme::scale_i32(3);
            for x in [cx - delta, cx + delta] {
                super::chrome::draw_symbol(surface, x, cy, super::chrome::Symbol::Right, ink);
            }
        }
    }

    fn is_interactive(&self) -> bool {
        self.has_more()
    }
    fn accepts_focus(&self) -> bool {
        self.has_more()
    }
    fn handle_mouse_move(&mut self, x: i32, _: i32) -> EventResponse {
        let hot = self.hits_more(x);
        if hot != self.hot {
            self.hot = hot;
            self.base.mark_dirty();
        }
        EventResponse::IGNORED
    }
    fn handle_mouse_leave(&mut self) {
        self.hot = false;
        self.base.hovered = false;
        self.base.mark_dirty();
    }
    fn handle_key_down(&mut self, key: u32, _: u32, _: u32) -> EventResponse {
        if self.has_more()
            && matches!(
                key,
                control::KEY_ENTER | control::KEY_SPACE | control::KEY_DOWN
            )
        {
            EventResponse::CLICK
        } else {
            EventResponse::IGNORED
        }
    }

    fn layout_children(&self, controls: &[Box<dyn Control>]) -> Option<Vec<ChildLayout>> {
        let pad = &self.base.padding;
        let mut layout = self.layout.borrow_mut();
        let mut slots = Vec::new();
        let mut children = Vec::new();
        for &id in &self.base.children {
            let Some(i) = find_idx(controls, id) else {
                continue;
            };
            let c = &controls[i];
            if !c.visible() {
                continue;
            }
            let role = match c.kind() {
                ControlKind::Button
                | ControlKind::IconButton
                | ControlKind::PlainButton
                | ControlKind::Toggle
                | ControlKind::Checkbox
                | ControlKind::RadioButton
                | ControlKind::LinkLabel => Role::Action,
                ControlKind::Divider => Role::Divider,
                ControlKind::Label | ControlKind::View | ControlKind::ImageView
                    if c.get_event_callback(control::EVENT_CLICK).is_some() =>
                {
                    Role::Action
                }
                ControlKind::Label if c.text().is_empty() => Role::Spacer,
                ControlKind::SearchField
                | ControlKind::TextField
                | ControlKind::AutoCompleteTextField
                | ControlKind::ComboBox
                | ControlKind::DropDown => Role::Field,
                _ => Role::Other,
            };
            let w = c.base().w;
            let width = layout
                .sized
                .iter()
                .find(|&&(cid, _, assigned)| id == cid && w == assigned)
                .map_or(w, |&(_, preferred, _)| preferred);
            children.push((c.base(), width));
            slots.push(Slot {
                role,
                width,
                hidden: false,
            });
        }
        let available = (self.base.w as i32 - pad.left - pad.right).max(0) as u32;
        let overflow = fit::fit(&mut slots, available, self.spacing);
        // The last hidden action may have freed more than the minimum
        // width of the chevron. Give those pixels back to editors first.
        if overflow {
            let mut free = available
                .saturating_sub(fit::MORE)
                .saturating_sub(self.spacing)
                .saturating_sub(fit::used(&slots, self.spacing));
            for ((_, preferred), slot) in children.iter().zip(&mut slots) {
                if slot.role == Role::Field && free > 0 {
                    let add = free.min(preferred.saturating_sub(slot.width));
                    slot.width += add;
                    free -= add;
                }
            }
        }
        layout.menu.clear();
        layout.sized.retain(|(id, _, _)| {
            self.base.children.contains(id) && !children.iter().any(|(b, _)| b.id == *id)
        });
        let mut x = pad.left;
        let mut result = Vec::new();
        let mut separator = false;
        let inner_h = self.base.h as i32 - pad.top - pad.bottom;
        for ((b, preferred), slot) in children.into_iter().zip(slots) {
            if slot.role == Role::Divider {
                separator = !layout.menu.is_empty();
            }
            if slot.hidden && slot.role == Role::Action {
                if separator {
                    layout.menu.push(0);
                }
                separator = false;
                layout.menu.push(b.id);
            }
            let width = if slot.hidden { preferred } else { slot.width };
            if width != preferred {
                layout.sized.push((b.id, preferred, width));
            }
            result.push(ChildLayout {
                id: b.id,
                x: if slot.hidden { self.base.w as i32 } else { x },
                y: pad.top + (inner_h - b.h as i32).max(0) / 2,
                w: (b.w != width).then_some(width),
                h: None,
            });
            if !slot.hidden {
                x += width as i32 + self.spacing as i32;
            }
        }
        debug_assert_eq!(overflow, !layout.menu.is_empty());
        Some(result)
    }

    fn set_size(&mut self, w: u32, h: u32) {
        self.base.w = w;
        // Enforce minimum height on resize too
        self.base.h = if h < MIN_HEIGHT { MIN_HEIGHT } else { h };
        self.base.mark_dirty();
    }
}

fn label(c: &dyn Control, index: usize) -> Vec<u8> {
    let b = c.base();
    let mut name = if c.text().is_empty() {
        b.tooltip_text.clone()
    } else {
        c.text().to_vec()
    };
    if name.is_empty() && c.kind() == ControlKind::IconButton {
        let names = [
            "", "New", "Open", "Save", "Save All", "Build", "Run", "Stop", "Settings", "Files",
            "Branch", "Search", "Refresh",
        ];
        name.extend_from_slice(names.get(b.state as usize).unwrap_or(&"").as_bytes());
    }
    if name.is_empty() {
        name = alloc::format!("Action {}", index).into_bytes();
    }
    // A user-supplied caption must never become an extra item, icon path,
    // disabled flag or menu separator in the context-menu wire format.
    for ch in &mut name {
        if *ch == b'|' || *ch < 32 {
            *ch = b' ';
        }
    }
    if name == b"-" {
        name.push(b' ');
    }
    name
}

#[derive(Copy, Clone)]
pub(crate) enum Target {
    Action(ControlId),
    Page(usize),
    Divider,
}

pub(crate) fn open(st: &mut crate::AnyuiState, owner: ControlId) {
    open_page(st, owner, 0)
}

pub(crate) fn open_page(st: &mut crate::AnyuiState, owner: ControlId, page: usize) {
    let Some(i) = find_idx(&st.controls, owner) else {
        return;
    };
    let Some(bar) = control::cast_ref::<Toolbar>(&st.controls[i], ControlKind::Toolbar) else {
        return;
    };
    let layout = bar.layout.borrow();
    let ids = &layout.menu;
    if ids.is_empty() || bar.base.disabled {
        return;
    }
    // Keep every row reachable, including in a low-resolution guest or
    // at a high display scale. Separators take less space than a full row.
    let rows = super::context_menu::ContextMenu::toolbar_capacity();
    let per_page = if ids.len() <= rows { rows } else { rows - 2 };
    let count = ids.len().div_ceil(per_page);
    if page >= count {
        return;
    }
    let chunk = &ids[page * per_page..((page + 1) * per_page).min(ids.len())];
    let mut targets = Vec::new();
    if page > 0 {
        targets.push(Target::Page(page - 1));
    }
    for (row, &id) in chunk.iter().enumerate() {
        if id != 0 {
            targets.push(Target::Action(id));
        } else if row != 0 && row + 1 != chunk.len() {
            targets.push(Target::Divider);
        }
    }
    if page + 1 < count {
        targets.push(Target::Page(page + 1));
    }
    drop(layout);
    let mut text = Vec::new();
    let mut icons = Vec::new();
    for (row, &target) in targets.iter().enumerate() {
        if row > 0 {
            text.push(b'|');
        }
        let id = match target {
            Target::Divider => {
                text.push(b'-');
                icons.push((Vec::new(), 0, 0));
                continue;
            }
            Target::Page(n) => {
                let caption = if n < page {
                    alloc::format!("«  {} / {}", n + 1, count)
                } else {
                    alloc::format!("{} / {}  »", n + 1, count)
                };
                text.extend_from_slice(caption.as_bytes());
                icons.push((Vec::new(), 0, 0));
                continue;
            }
            Target::Action(id) => id,
        };
        let Some(ci) = find_idx(&st.controls, id) else {
            return;
        };
        let c = &st.controls[ci];
        if c.base().disabled {
            text.push(0x1d);
        }
        if matches!(
            c.kind(),
            ControlKind::Checkbox | ControlKind::Toggle | ControlKind::RadioButton
        ) && c.base().state != 0
        {
            text.extend_from_slice("✓ ".as_bytes());
        }
        text.extend_from_slice(&label(&**c, page * per_page + row + 1));
        let icon = control::cast_ref::<super::icon_button::IconButton>(c, ControlKind::IconButton);
        icons.push(icon.map_or_else(
            || (Vec::new(), 0, 0),
            |b| (b.icon_pixels.clone(), b.icon_w, b.icon_h),
        ));
    }
    let menu_id = st.next_id;
    st.next_id += 1;
    let mut menu = super::create_control(ControlKind::ContextMenu, menu_id, 0, 0, 0, 0, 0, &text);
    if let Some(cm) =
        control::cast_mut::<super::context_menu::ContextMenu>(&mut menu, ControlKind::ContextMenu)
    {
        cm.set_toolbar(owner, targets, icons);
    }
    st.controls.push(menu);
    crate::open_popup(st, owner, menu_id, true, None);
    if st.popup.as_ref().map(|p| p.menu_id) != Some(menu_id) {
        st.controls.retain(|c| c.id() != menu_id);
    }
}
