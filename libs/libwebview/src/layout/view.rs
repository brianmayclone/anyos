//! Boxes whose place depends on the visible part of the page: fixed boxes
//! (CSS Positioned Layout 3, 2.1) and sticky ones (3.4).
//!
//! The layout leaves both where they are without any scrolling. The distance
//! to the place on the screen is kept beside it, so painting, hit testing
//! and controls agree, and scrolling needs no layout.

use super::*;
use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// No property of the layout: boxes compare equal at any scroll position, and
/// lists that several layouts share can be moved.
#[derive(Default)]
pub struct ViewShift(AtomicI32);

impl Clone for ViewShift {
    fn clone(&self) -> Self {
        Self(AtomicI32::new(self.0.load(Relaxed)))
    }
}

impl PartialEq for ViewShift {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What scrolling changed.
#[derive(Default)]
pub(crate) struct Moved {
    /// Parts of the document to paint again, from and to.
    pub ranges: Vec<(i32, i32)>,
    /// Controls and how far they went.
    pub controls: Vec<(NodeId, i32)>,
    /// All sticky boxes away from their place in the flow.
    pub stuck: Vec<(NodeId, i32)>,
}

#[derive(Clone, Copy)]
struct Around {
    /// Where the coordinates of the box start.
    y: i32,
    /// The visible part of the page.
    view: (i32, i32),
    /// The visible part of the nearest scroll container.
    port: (i32, i32),
    /// The containing block.
    block: (i32, i32),
}

impl LayoutBox {
    pub(crate) fn has_border(&self) -> bool {
        self.border_top_width > 0 || self.border_right_width > 0 || self.border_bottom_width > 0 || self.border_left_width > 0
    }

    /// Top edge in the document. `parent_y` is where the parent's content starts.
    pub(crate) fn shown_y(&self, parent_y: i32) -> i32 {
        (if self.is_fixed { 0 } else { parent_y }) + self.y + self.view_shift.0.load(Relaxed)
    }

    /// Move fixed and sticky boxes to where they belong while `view` is seen.
    pub(crate) fn follow_view(&self, top: i32, height: i32) -> Moved {
        let mut moved = Moved::default();
        let view = (top, top.saturating_add(height));
        self.follow(Around { y: 0, view, port: view, block: view }, &mut moved);
        moved.ranges.sort_unstable();
        moved.ranges.dedup_by(|next, prev| {
            let joined = next.0 <= prev.1;
            if joined {
                prev.1 = prev.1.max(next.1);
            }
            joined
        });
        moved
    }

    fn follow(&self, around: Around, moved: &mut Moved) {
        if !self.subtree_has_viewport_positioned {
            return;
        }
        let old = self.view_shift.0.load(Relaxed);
        let shift = if self.is_fixed {
            around.view.0
        } else if self.is_sticky {
            self.stick(around)
        } else {
            0
        };
        let before = (shift != old).then(|| self.painted(self.shown_y(around.y))).flatten();
        self.view_shift.0.store(shift, Relaxed);
        if self.is_sticky && shift != 0 {
            moved.stuck.extend(self.node_id.map(|id| (id, shift)));
        }
        if shift != old {
            self.move_controls(shift - old, moved);
        }
        let y = self.shown_y(around.y);
        let mut inside = Around { y: y - self.scroll_top, ..around };
        if self.overflow_hidden {
            inside.port = (y + self.border_top_width, y + self.height - self.border_bottom_width);
        }
        // Rows only group cells, whose containing block is the table.
        if self.node_id.is_some() && !self.is_table_row {
            let end = self.height - self.border_bottom_width - self.padding.bottom;
            let reach = if self.overflow_hidden { end.max(self.subtree_bottom) } else { end };
            inside.block = (inside.y + self.border_top_width + self.padding.top, inside.y + reach);
        }
        for child in self.children.iter() {
            child.follow(inside, moved);
        }
        if shift != old {
            moved.ranges.extend(before);
            moved.ranges.extend(self.painted(y));
        }
    }

    fn stick(&self, around: Around) -> i32 {
        // A transform moves the box from where it sticks.
        let flow = around.y + self.y - self.shift.map_or(0, |shift| shift[1]);
        let mut y = flow;
        if let Some(bottom) = self.stick_to[1] {
            let highest = around.block.0 + self.margin.top;
            y = y.min((around.port.1 - bottom - self.height).max(highest.min(flow)));
        }
        // The top edge wins if there is no room for both.
        if let Some(top) = self.stick_to[0] {
            let lowest = around.block.1 - self.margin.bottom - self.height;
            y = y.max((around.port.0 + top).min(lowest.max(flow)));
        }
        y - flow
    }

    fn move_controls(&self, by: i32, moved: &mut Moved) {
        if self.form_field.is_some() {
            moved.controls.extend(self.node_id.map(|id| (id, by)));
        }
        for child in self.children.iter().filter(|child| !child.is_fixed) {
            child.move_controls(by, moved);
        }
    }

    /// The part of the document that shows something of this subtree. Large
    /// empty layers over the page are common and must not cost a repaint.
    fn painted(&self, y: i32) -> Option<(i32, i32)> {
        if self.subtree_hidden || self.opacity <= 0 {
            return None;
        }
        if self.subtree_has_rotation || (self.effects.transform_sx, self.effects.transform_sy) != (1000, 1000) {
            let reach = self.reach().max(self.subtree_bottom);
            return Some((y - reach, y + reach + 1));
        }
        let none = crate::style::BackgroundImageVal::None;
        let plain = self.visibility_hidden
            || !self.children.is_empty()
                && self.bg_color >> 24 == 0
                && self.background.image == none
                && self.background.rest.is_empty()
                && (self.effects.outline_width, self.effects.backdrop_filter_blur) == (0, 0)
                && !self.has_border()
                && self.box_shadows.is_empty()
                && self.text.is_none()
                && self.image_src.is_none()
                && self.list_marker.is_none()
                && self.form_field.is_none();
        let mut range = (!plain).then(|| {
            let shadow = self.box_shadows.iter().map(|s| s.offset_y.abs() + 2 * s.blur.abs() + s.spread.abs());
            let text = self.text_shadows.iter().map(|s| s.offset_y.abs() + 2 * s.blur.abs());
            let edge = shadow.chain(text).max().unwrap_or(0)
                .max(self.effects.outline_width + self.effects.outline_offset.max(0))
                .max(if self.text.is_some() { self.font_size.px() / 2 } else { 0 });
            (y - edge, y + self.height + edge)
        });
        let clip = self.overflow_hidden.then_some((y, y + self.height));
        for child in self.children.iter().filter(|child| !child.is_fixed) {
            let Some((mut top, mut bottom)) = child.painted(child.shown_y(y - self.scroll_top)) else { continue };
            if let Some(clip) = clip.filter(|_| !child.is_out_of_flow) {
                (top, bottom) = (top.max(clip.0), bottom.min(clip.1));
            }
            if top < bottom {
                range = Some(range.map_or((top, bottom), |r| (r.0.min(top), r.1.max(bottom))));
            }
        }
        range
    }
}
