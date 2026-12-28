//! How large a page is.
use super::*;

/// Permit wide, in-flow desktop containers to extend the native scroll surface.
/// Fixed overlays, off-canvas menus and overflow-clipped descendants do not
/// determine the page width. Tiles span the full surface, so bound allocation.
pub(crate) fn document_paint_width(
    dom: &dom::Dom,
    styles: &[style::ComputedStyle],
    root: &LayoutBox,
    available: i32,
) -> i32 {
    if dom.active_modal().is_some()
        || viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_x, style::OverflowVal::Hidden)) {
        return available.max(1);
    }
    fn visit(b: &LayoutBox, parent_x: i32, available: i32, right: &mut i32) {
        if b.is_out_of_flow || b.is_fixed || b.subtree_hidden || b.subtree_width <= available {
            return;
        }
        let x = parent_x.saturating_add(b.x);
        if b.node_id.is_some() && b.width > available && b.height > 0 && x >= 0 && x < available {
            *right = (*right).max(x.saturating_add(b.width));
        }
        if !b.overflow_hidden && !b.clips_across {
            for child in &b.children {
                visit(child, x, available, right);
            }
        }
    }
    let mut right = available;
    visit(root, 0, available, &mut right);
    right.min(available.max(4096)).max(1)
}

/// The root overflow applies to the viewport. For HTML documents with
/// visible root overflow the browser propagates the body's overflow instead.
/// A clipped desktop or full-screen application must not grow scrollbars
/// when an off-screen child moves beyond the viewport.
pub(crate) fn viewport_style<'a>(dom: &dom::Dom, styles: &'a [style::ComputedStyle]) -> Option<&'a style::ComputedStyle> {
    use style::OverflowVal;
    let html = dom.find_html().and_then(|id| styles.get(id));
    html.filter(|s| {
        !matches!(s.overflow_x, OverflowVal::Visible) ||
        !matches!(s.overflow_y, OverflowVal::Visible)
    }).or_else(|| dom.find_body().and_then(|id| styles.get(id)))
}

// A modal can cover the viewport itself, or place a narrower dialog
// above a separate fixed backdrop. Only block document scrolling when
// the visible combination covers the viewport. The locked ScrollView
// then forwards wheel input to the scrollable children of the dialog.
pub(crate) fn viewport_modal(dom: &dom::Dom, root: &LayoutBox, width: i32, height: i32) -> bool {
    #[derive(Default)]
    struct Coverage {
        dialog: bool,
        backdrop: bool,
    }

    fn visit(dom: &dom::Dom, bx: &LayoutBox, w: i32, h: i32, seen: &mut Coverage) -> bool {
        if !bx.subtree_has_viewport_positioned || bx.opacity == 0 {
            return false;
        }
        if bx.is_fixed && !bx.visibility_hidden && !bx.pointer_events_none
            && bx.y <= 0 && bx.y.saturating_add(bx.height) >= h
            && bx.width > 0 && bx.x < w && bx.x.saturating_add(bx.width) > 0
        {
            let covers = bx.x <= 0 && bx.x.saturating_add(bx.width) >= w;
            if bx.node_id.is_some_and(|id| {
                dom.attr(id, "aria-modal").is_some_and(|s| s.eq_ignore_ascii_case("true"))
                    && (dom.tag(id) == Some(dom::Tag::Dialog)
                        || matches!(dom.attr(id, "role"), Some("dialog" | "alertdialog")))
            }) {
                if covers {
                    return true;
                }
                seen.dialog = true;
            } else if covers && bx.bg_color >> 24 != 0 {
                seen.backdrop = true;
            }
            if seen.dialog && seen.backdrop {
                return true;
            }
        }
        bx.children.iter().any(|child| visit(dom, child, w, h, seen))
    }
    visit(dom, root, width, height, &mut Coverage::default())
}

pub(crate) fn document_height(
    dom: &dom::Dom,
    styles: &[style::ComputedStyle],
    root: &LayoutBox,
    viewport_height: u32,
) -> i32 {
    use style::OverflowVal;
    if viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_y, OverflowVal::Hidden))
        || viewport_modal(dom, root, root.width, viewport_height as i32)
    {
        return viewport_height.max(1) as i32;
    }
    calc_total_height(root)
}

/// Calculate total document height from the root layout box.
/// Fixed-position boxes are excluded — they are viewport-anchored and do not
/// contribute to the scrollable document height.
pub(crate) fn calc_total_height(root: &LayoutBox) -> i32 {
    let mut lowest = root.y + root.height + root.margin.bottom.max(0);
    root.children.iter().rev().for_each(|child| extend_height(child, root.y, &mut lowest));
    lowest
}

/// Nothing is below `subtree_bottom`. As the last box usually is the lowest,
/// most others need not be opened.
pub(crate) fn extend_height(bx: &LayoutBox, parent_y: i32, lowest: &mut i32) {
    let y = parent_y + bx.y;
    if bx.is_fixed || y + bx.subtree_bottom <= *lowest {
        return;
    }
    *lowest = (*lowest).max(y + bx.height);
    // Clipped descendants belong to the nested scroll area. Counting
    // them again makes the outer document move at the inner boundary.
    if !bx.overflow_hidden {
        bx.children.iter().rev().for_each(|child| extend_height(child, y, lowest));
    }
}
