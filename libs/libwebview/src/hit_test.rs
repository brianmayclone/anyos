//! Find the box under a point. Boxes are visited in the order in which they
//! are painted, see `DisplayList::flatten`: the last one painted wins.

use alloc::vec::Vec;

use crate::layout::{LayerPlace, LayoutBox, CONTEXT_BOX, PLAIN_CONTENT};
use crate::renderer;

pub(crate) struct Hit {
    /// An element, or the text of an inline element.
    pub node: usize,
    fixed: Option<usize>,
    /// Boxes with clipped overflow around the hit, from the inside out.
    pub scrollers: Vec<usize>,
}

/// Whether an ancestor clips the point away, separately for content in flow,
/// absolute boxes and fixed boxes: they have different containing blocks.
#[derive(Clone, Copy, Default)]
struct Clipped {
    flow: bool,
    absolute: bool,
    fixed: bool,
}

#[derive(Clone, Copy)]
struct Around {
    x: i32,
    y: i32,
    clipped: Clipped,
    visible: bool,
    /// The outermost visible fixed box around, by its address.
    fixed: Option<usize>,
}

struct Search {
    x: i32,
    y: i32,
    layers: u32,
    place: LayerPlace,
    scrollers: Vec<usize>,
    best: Option<(LayerPlace, Hit)>,
    /// A node of interest and the fixed box around it.
    asked: Option<usize>,
    asked_fixed: Option<usize>,
}

pub(crate) fn hit_test(root: &LayoutBox, x: i32, y: i32) -> Option<Hit> {
    search(root, x, y, None).best.map(|(_, hit)| hit)
}

/// Whether a fixed layer such as a dialog or a header hides `node` at a
/// point. Native controls are above everything the page paints, so they have
/// to give way. A label in the same layer does not count.
pub(crate) fn behind_fixed_layer(root: &LayoutBox, node: usize, x: i32, y: i32) -> bool {
    let found = search(root, x, y, Some(node));
    found.best.is_some_and(|(_, hit)| {
        hit.node != node && hit.fixed.is_some() && hit.fixed != found.asked_fixed
    })
}

fn search(root: &LayoutBox, x: i32, y: i32, asked: Option<usize>) -> Search {
    let mut search = Search {
        x, y, layers: 0, place: PLAIN_CONTENT, scrollers: Vec::new(), best: None,
        asked, asked_fixed: None,
    };
    search.layer(root, Around {
        x: 0, y: 0, clipped: Clipped::default(), visible: true, fixed: None,
    });
    search
}

impl Search {
    fn offer(&mut self, place: LayerPlace, hit: Hit) {
        if self.best.as_ref().is_none_or(|(best, _)| place >= *best) {
            self.best = Some((place, hit));
        }
    }

    fn layer(&mut self, bx: &LayoutBox, around: Around) {
        if !bx.is_layer() {
            return self.visit(bx, around);
        }
        self.layers += 1;
        let own = (bx.layer_level(), self.layers);
        let outer = self.place;
        if bx.is_stacking_context() {
            let others = self.best.take();
            self.place = CONTEXT_BOX;
            self.visit(bx, around);
            let inner = core::mem::replace(&mut self.best, others);
            if let Some((_, hit)) = inner {
                self.offer(own, hit);
            }
        } else {
            self.place = own;
            self.visit(bx, around);
        }
        self.place = outer;
    }

    fn visit(&mut self, bx: &LayoutBox, mut around: Around) {
        // A hidden overlay must not intercept clicks on visible siblings.
        // Opacity alone, unlike visibility, does not disable pointer events.
        if bx.subtree_hidden {
            return;
        }
        let (x, y) = (if bx.is_fixed { bx.x } else { around.x + bx.x }, bx.shown_y(around.y));
        if !renderer::clip_path_contains(bx, self.x - x, self.y - y) {
            return;
        }
        let clipped = &mut around.clipped;
        if bx.is_fixed {
            clipped.flow = clipped.fixed;
        } else if bx.is_out_of_flow {
            clipped.flow = clipped.absolute;
        }
        let inside = self.x >= x && self.x < x + bx.width && self.y >= y && self.y < y + bx.height;
        around.visible &= bx.opacity > 0;
        if bx.is_fixed && around.visible {
            around.fixed = around.fixed.or(Some(bx as *const LayoutBox as usize));
        }
        if self.asked.is_some() && bx.node_id == self.asked {
            self.asked_fixed = around.fixed;
        }
        let scroller = bx.node_id.filter(|_| bx.overflow_hidden);
        self.scrollers.extend(scroller);
        if inside && !clipped.flow && !bx.pointer_events_none && !bx.visibility_hidden {
            if let Some(node) = bx.node_id.or(bx.text_node) {
                let scrollers = self.scrollers.iter().rev().copied().collect();
                self.offer(self.place, Hit { node, fixed: around.fixed, scrollers });
            }
        }
        clipped.flow |= bx.overflow_hidden && !inside
            || bx.clips_across && !(self.x >= x && self.x < x + bx.width);
        let (absolute, fixed) = bx.contains_positioned();
        if absolute {
            clipped.absolute = clipped.flow;
        }
        if fixed {
            clipped.fixed = clipped.flow;
        }
        let reachable = !clipped.flow
            || bx.subtree_has_positioned && !(clipped.absolute && clipped.fixed);
        if reachable {
            let outer = self.place;
            if outer == CONTEXT_BOX {
                self.place = PLAIN_CONTENT;
            }
            around.x = x - bx.scroll_left;
            around.y = y - bx.scroll_top;
            for child in bx.children_in_order() {
                self.layer(child, around);
            }
            self.place = outer;
        }
        if scroller.is_some() {
            self.scrollers.pop();
        }
    }
}
