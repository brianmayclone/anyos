//! Layout engine — Windows Forms-inspired Dock layout with Padding and Margin.
//!
//! Called once per frame before rendering. Processes the control tree top-down,
//! positioning children based on their Dock style, Padding, and Margin.
//!
//! # Dock Algorithm
//! 1. Calculate parent's client area (bounds minus padding)
//! 2. Process docked children in insertion order:
//!    - Top: full width at top of remaining area
//!    - Bottom: full width at bottom of remaining area
//!    - Left: full height at left of remaining area
//!    - Right: full height at right of remaining area
//!    - Fill: all remaining area
//! 3. Children with Dock::None keep their manual (x, y) positions; the ones
//!    with other anchors than left and top follow the parent's edges
//! 4. Recurse into all children
//! 5. After recursion, auto-size controls compute their height from children,
//!    then dock layout is re-run so subsequent siblings use the correct heights.

use crate::control::{find_idx, Control, ControlId, ControlKind, DockStyle};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Longer texts belong into a text area.
const MAX_TEXT_LINES: usize = 12;

fn header_offset(parent: &dyn Control) -> u32 {
    if parent.kind() == ControlKind::Expander { crate::controls::expander::HEADER_HEIGHT } else { 0 }
}

/// Run standard dock layout on a parent's children, positioning them according
/// to their dock style within the parent's client area.
fn dock_layout(controls: &mut Vec<Box<dyn Control>>, parent_idx: usize, children: &[ControlId]) {
    let pad = controls[parent_idx].base().padding;
    // A scrollbar takes its strip from the content, not from the right edge
    // of docked children. Otherwise they would need a horizontal one as well.
    let pw = if controls[parent_idx].kind() == ControlKind::ScrollView {
        crate::controls::scroll_view::viewport_size(controls, controls[parent_idx].id()).0
    } else {
        controls[parent_idx].base().w
    };
    // Expander child coordinates already start below the header in paint,
    // accessibility and hit testing. Reserve that height exactly once here.
    let ph = controls[parent_idx].base().h.saturating_sub(header_offset(&*controls[parent_idx]));

    let mut area_left = pad.left;
    let mut area_top = pad.top;
    if let Some(group) = crate::control::cast_ref::<crate::controls::groupbox::GroupBox>(
        &controls[parent_idx], ControlKind::GroupBox,
    ) {
        area_top += group.title_height() as i32;
    }
    let mut area_right = pw as i32 - pad.right;
    let mut area_bottom = ph as i32 - pad.bottom;

    for &child_id in children {
        let ci = match find_idx(controls, child_id) {
            Some(i) => i,
            None => continue,
        };

        if !controls[ci].base().visible {
            continue;
        }

        let dock = controls[ci].base().dock;
        let margin = controls[ci].base().margin;

        match dock {
            DockStyle::Top => {
                let w = (area_right - area_left - margin.left - margin.right).max(0) as u32;
                let ch = text_height(&controls[ci], w);
                let x = area_left + margin.left;
                let y = area_top + margin.top;
                controls[ci].set_position(x, y);
                controls[ci].set_size(w, ch);
                area_top += ch as i32 + margin.top + margin.bottom;
            }
            DockStyle::Bottom => {
                let w = (area_right - area_left - margin.left - margin.right).max(0) as u32;
                let ch = text_height(&controls[ci], w);
                let x = area_left + margin.left;
                let y = area_bottom - ch as i32 - margin.bottom;
                controls[ci].set_position(x, y);
                controls[ci].set_size(w, ch);
                area_bottom -= ch as i32 + margin.top + margin.bottom;
            }
            DockStyle::Left => {
                let cw = caption_width(&controls[ci]);
                let x = area_left + margin.left;
                let y = area_top + margin.top;
                let h = (area_bottom - area_top - margin.top - margin.bottom).max(0) as u32;
                controls[ci].set_position(x, y);
                controls[ci].set_size(cw, h);
                area_left += cw as i32 + margin.left + margin.right;
            }
            DockStyle::Right => {
                let cw = caption_width(&controls[ci]);
                let x = area_right - cw as i32 - margin.right;
                let y = area_top + margin.top;
                let h = (area_bottom - area_top - margin.top - margin.bottom).max(0) as u32;
                controls[ci].set_position(x, y);
                controls[ci].set_size(cw, h);
                area_right -= cw as i32 + margin.left + margin.right;
            }
            DockStyle::Fill => {
                let x = area_left + margin.left;
                let y = area_top + margin.top;
                let w = (area_right - area_left - margin.left - margin.right).max(0) as u32;
                let h = (area_bottom - area_top - margin.top - margin.bottom).max(0) as u32;
                controls[ci].set_position(x, y);
                controls[ci].set_size(w, h);
            }
            DockStyle::None => {
                // Manual positioning, except for held sides.
                if !controls[ci].base().anchor.follows() {
                    continue;
                }
                let parent = (controls[parent_idx].base().w, controls[parent_idx].base().h);
                if let Some((x, y, w, h)) = controls[ci].base().anchor.place(parent) {
                    // A length the parent does not decide stays the control's own.
                    let (wide, high) = controls[ci].base().anchor.stretches();
                    let (own_w, own_h) = controls[ci].size();
                    controls[ci].set_position(x, y);
                    controls[ci].set_size(if wide { w } else { own_w }, if high { h } else { own_h });
                } else {
                    remember_place(controls, ci, parent_idx);
                }
            }
        }
    }
}

/// The control's present place becomes the one its anchors start from. A
/// parent without a size has no edges yet; the next layout tries again.
pub fn remember_place(controls: &mut [Box<dyn Control>], idx: usize, parent_idx: usize) {
    let (pw, ph) = (controls[parent_idx].base().w, controls[parent_idx].base().h);
    let base = controls[idx].base_mut();
    if pw == 0 || ph == 0 {
        base.anchor.forget();
        return;
    }
    let place = (base.x, base.y, base.w, base.h);
    base.anchor.remember(place, (pw, ph));
}

/// Auto-size a control's height to fit its children.
///
/// Scans all visible children and sets the control's height to the maximum
/// bottom edge (child y + child h + child margin bottom) plus the control's
/// own bottom padding.
fn auto_size_height(controls: &mut Vec<Box<dyn Control>>, idx: usize, children: &[ControlId]) {
    let pad = controls[idx].base().padding;
    let mut max_bottom = 0i32;
    for &child_id in children {
        if let Some(ci) = find_idx(controls, child_id) {
            let b = controls[ci].base();
            if b.visible {
                let bottom = b.y + b.h as i32 + b.margin.bottom;
                if bottom > max_bottom {
                    max_bottom = bottom;
                }
            }
        }
    }
    let header = header_offset(&*controls[idx]);
    let content_h = if header > 0 && controls[idx].base().state == 0 {
        header
    } else {
        header + (max_bottom + pad.bottom).max(0) as u32
    };
    let w = controls[idx].base().w;
    controls[idx].set_size(w, content_h);
}

/// Perform layout for a control and all its descendants.
pub fn perform_layout(controls: &mut Vec<Box<dyn Control>>, id: ControlId) {
    layout_once(controls, id);
    // Narrower text can wrap onto more lines and make a scrollbar necessary
    // after all. Three passes settle this case without oscillating forever.
    for _ in 0..2 {
        let Some(idx) = find_idx(controls, id) else { return };
        if controls[idx].kind() != ControlKind::ScrollView
            || !crate::controls::scroll_view::remeasure(controls, idx)
        {
            return;
        }
        layout_once(controls, id);
    }
}

fn layout_once(controls: &mut Vec<Box<dyn Control>>, id: ControlId) {
    let idx = match find_idx(controls, id) {
        Some(i) => i,
        None => return,
    };

    let children: Vec<ControlId> = controls[idx].base().children.to_vec();
    if children.is_empty() {
        return;
    }

    // Check if this control has a custom layout (StackPanel, FlowPanel, etc.)
    let custom_layouts = controls[idx].layout_children(controls);
    let used_standard_layout;

    if let Some(layouts) = custom_layouts {
        used_standard_layout = false;
        // Apply custom layout changes
        for cl in layouts {
            if let Some(ci) = find_idx(controls, cl.id) {
                controls[ci].set_position(cl.x, cl.y);
                if let Some(w) = cl.w {
                    if let Some(h) = cl.h {
                        controls[ci].set_size(w, h);
                    } else {
                        let old_h = controls[ci].base().h;
                        controls[ci].set_size(w, old_h);
                    }
                } else if let Some(h) = cl.h {
                    let old_w = controls[ci].base().w;
                    controls[ci].set_size(old_w, h);
                }
            }
        }
    } else {
        used_standard_layout = true;
        // Standard dock layout — pass 1 (sets widths correctly; heights of
        // auto-size children may still be 0).
        dock_layout(controls, idx, &children);
    }

    // Recurse into children — this auto-sizes any child that needs it.
    for &child_id in &children {
        perform_layout(controls, child_id);
    }

    // After recursion, auto-size children now have their correct heights.
    // Re-run dock layout so that subsequent siblings are positioned using
    // the real heights (pass 2). Only needed for standard dock layout AND
    // only if at least one child has auto_size / is a StackPanel/FlowPanel.
    if used_standard_layout {
        let idx = match find_idx(controls, id) {
            Some(i) => i,
            None => return,
        };
        // Check if any child needs auto-sizing (if not, skip expensive 2nd pass)
        let has_auto_size_child = children.iter().any(|&cid| {
            find_idx(controls, cid)
                .map(|ci| {
                    let kind = controls[ci].kind();
                    kind == ControlKind::StackPanel
                        || kind == ControlKind::FlowPanel
                        || controls[ci].base().auto_size
                })
                .unwrap_or(false)
        });
        if has_auto_size_child {
            let size = |controls: &Vec<Box<dyn Control>>, cid| {
                find_idx(controls, cid).map(|ci| (controls[ci].base().w, controls[ci].base().h))
            };
            let before: Vec<_> = children.iter().map(|&cid| size(controls, cid)).collect();
            dock_layout(controls, idx, &children);
            // The real heights leave a sibling more or less room. Its content
            // was arranged for the old size.
            for (&cid, old) in children.iter().zip(before) {
                if size(controls, cid) != old {
                    perform_layout(controls, cid);
                }
            }
        }
    }

    // Auto-size this control's own height if needed (StackPanel always, or
    // any control with auto_size = true).
    let idx = match find_idx(controls, id) {
        Some(i) => i,
        None => return,
    };
    let should_auto_size = controls[idx].kind() == ControlKind::StackPanel
        || controls[idx].kind() == ControlKind::FlowPanel
        || controls[idx].base().auto_size;
    if should_auto_size {
        auto_size_height(controls, idx, &children);
    }
}

/// Height of a docked control. A label with automatic size is as high as its
/// text needs at this width, so narrow windows do not cut sentences.
fn text_height(control: &alloc::boxed::Box<dyn Control>, width: u32) -> u32 {
    let base = control.base();
    if control.kind() != ControlKind::Label || !base.auto_size || width == 0 {
        return base.h;
    }
    let Some(text) = control.text_base() else { return base.h };
    let Ok(line) = core::str::from_utf8(&text.text) else { return base.h };
    let style = text.text_style;
    // Scaled glyphs can be a little wider than measured here.
    let room = (width as i32 - base.padding.left - base.padding.right).max(0) as u32 * 98 / 100;
    let measure = |s: &str| crate::draw::measure_text_ex(s.as_bytes(), style.font_id, style.font_size).0 as u32;
    let lines = if line.contains('\n') || measure(line) <= room {
        line.split('\n').count()
    } else {
        crate::dialogs::layout::fill(line, room, MAX_TEXT_LINES, measure).map_or(1, |t| t.split('\n').count())
    };
    // The same line step as in the label, rounded up, and some air.
    let step = (style.font_size as u32 * 4).div_ceil(3);
    lines as u32 * step + 4 + (base.padding.top + base.padding.bottom).max(0) as u32
}

/// Width of a control docked to a side. A button grows with its caption, so a
/// longer translation is not cut off; its neighbours take the remaining space.
fn caption_width(control: &alloc::boxed::Box<dyn Control>) -> u32 {
    let width = control.base().w;
    if control.kind() != ControlKind::Button || width == 0 {
        return width;
    }
    let Some(text) = control.text_base().filter(|t| !t.text.is_empty()) else {
        return width;
    };
    let style = text.text_style;
    let (needed, _) = crate::draw::measure_text_ex(&text.text, style.font_id, style.font_size);
    width.max(needed as u32 + 20)
}
