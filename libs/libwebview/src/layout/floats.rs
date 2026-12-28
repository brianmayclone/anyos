//! Floating boxes and the space beside them.

use super::*;

/// Hands the floats around a block to the layout of its content. Everything
/// in a block formatting context shares its floats (CSS 2, section 9.4.1).
#[derive(Default)]
pub(crate) struct Around {
    pub(super) sent: core::cell::RefCell<Vec<PlacedFloat>>,
    /// Blocks being laid out that have floats beside them.
    pub(super) open: core::cell::RefCell<Vec<(NodeId, Vec<PlacedFloat>)>>,
}

// Copies of the styles belong to other passes.
impl Clone for Around {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for Around {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Around {
    pub(super) fn send(&self, floats: Vec<PlacedFloat>) {
        self.sent.replace(floats);
    }

    pub(super) fn arrive(&self) -> Box<[PlacedFloat]> {
        core::mem::take(&mut *self.sent.borrow_mut()).into_boxed_slice()
    }

    pub(super) fn enter(&self, node: NodeId, floats: &[PlacedFloat]) {
        if !floats.is_empty() {
            self.open.borrow_mut().push((node, floats.to_vec()));
        }
    }

    pub(super) fn leave(&self, floats: &[PlacedFloat]) {
        if !floats.is_empty() {
            self.open.borrow_mut().pop();
        }
    }

    pub(super) fn of(&self, node: NodeId) -> Vec<PlacedFloat> {
        self.open.borrow().last().filter(|(open, _)| *open == node).map(|(_, floats)| floats.clone()).unwrap_or_default()
    }
}

/// The room that floats leave for the lines of a paragraph.
pub(crate) struct LineSpace<'a> {
    pub(super) floats: &'a mut FloatContext,
    /// Where the first line starts.
    pub(super) top: i32,
    /// The floats that stood between the lines.
    pub(super) placed: Vec<LayoutBox>,
}

impl LineSpace<'_> {
    /// Distance from the content edge and width of a line at `y`.
    pub(super) fn at(&self, y: i32, height: i32) -> (i32, i32) {
        let y = self.top + y;
        (self.floats.left_intrusion_at(y, height), self.floats.available_width_at(y, height))
    }

    pub(super) fn is_free(&self) -> bool {
        self.floats.floats.is_empty()
    }

    /// Place a float that belongs to a line at `y` or below it.
    pub(super) fn place(&mut self, float: LayoutBox, style: &ComputedStyle, y: i32, edge: i32) {
        let float = self.floats.place(float, style, self.top + y, edge);
        self.placed.push(float);
    }

    /// The first position from `y` on with room for `width`.
    pub(super) fn below(&self, y: i32, height: i32, width: i32) -> i32 {
        self.floats.find_y_for_float(FloatVal::None, width, height, self.top + y) - self.top
    }
}

/// Lay out a float, an inline block or an aligned block. Without a width of
/// its own it is as wide as its content (CSS 2, section 10.3.5).
pub(super) fn build_fitting(
    dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId, available: i32,
    images: &ImageCache, viewport_w: i32, parent_height: i32,
) -> LayoutBox {
    let width = fitting_width(dom, styles, pseudo, id, available, available, images, viewport_w);
    block::build_block_internal(
        dom, styles, pseudo, id, available, images, viewport_w, parent_height, 0, None, width, None, None, None,
    )
}

/// Whether the content of a block flows around the floats beside it.
pub(super) fn shares_floats(dom: &Dom, node: NodeId, style: &ComputedStyle) -> bool {
    matches!(style.display, Display::Block | Display::ListItem)
        && !establishes_block_formatting_context(style)
        && style.table_part == crate::style::TablePart::None
        && style.generated.content_url.is_none()
        && !matches!(dom.tag(node), Some(
            Tag::Hr | Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Input | Tag::Textarea
                | Tag::Select | Tag::Button | Tag::Fieldset | Tag::Table
        ))
}

#[derive(Clone, PartialEq)]
pub(super) struct PlacedFloat {
    pub(super) side: FloatVal, // Left or Right
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
}

pub(crate) struct FloatContext {
    pub(super) floats: Vec<PlacedFloat>,
    pub(super) container_width: i32,
}

impl FloatContext {
    pub(super) fn new(container_width: i32) -> Self {
        FloatContext {
            floats: Vec::new(),
            container_width,
        }
    }

    /// Total width consumed by left floats overlapping the given Y band.
    pub(super) fn left_intrusion_at(&self, y: i32, h: i32) -> i32 {
        let mut max_right = 0i32;
        for f in &self.floats {
            if f.side == FloatVal::Left && f.y < y.saturating_add(h) && f.y.saturating_add(f.height) > y {
                let right = f.x.saturating_add(f.width);
                if right > max_right {
                    max_right = right;
                }
            }
        }
        max_right
    }

    /// Total width consumed by right floats overlapping the given Y band.
    pub(super) fn right_intrusion_at(&self, y: i32, h: i32) -> i32 {
        let mut max_left = self.container_width;
        for f in &self.floats {
            if f.side == FloatVal::Right && f.y < y.saturating_add(h) && f.y.saturating_add(f.height) > y {
                if f.x < max_left {
                    max_left = f.x;
                }
            }
        }
        self.container_width.saturating_sub(max_left)
    }

    /// Available horizontal space at a given Y band.
    pub(super) fn available_width_at(&self, y: i32, h: i32) -> i32 {
        let li = self.left_intrusion_at(y, h);
        let ri = self.right_intrusion_at(y, h);
        self.container_width.saturating_sub(li).saturating_sub(ri).max(0)
    }

    /// Y position past which all floats matching `clear` are cleared.
    pub(super) fn clear_y(&self, clear: ClearVal) -> i32 {
        let mut max_bottom = 0i32;
        for f in &self.floats {
            let dominated = match clear {
                ClearVal::Left => f.side == FloatVal::Left,
                ClearVal::Right => f.side == FloatVal::Right,
                ClearVal::Both => true,
                ClearVal::None => false,
            };
            if dominated {
                let bot = f.y.saturating_add(f.height);
                if bot > max_bottom {
                    max_bottom = bot;
                }
            }
        }
        max_bottom
    }

    /// Put a float at the first place from `y` on. `edge` is the distance of
    /// the content from the box around it.
    pub(super) fn place(&mut self, mut placed: LayoutBox, style: &ComputedStyle, y: i32, edge: i32) -> LayoutBox {
        let width = placed.width + placed.margin.left + placed.margin.right;
        let height = placed.height + placed.margin.top + placed.margin.bottom;
        let y = self.find_y_for_float(style.float, width, height, y.max(self.clear_y(style.clear)));
        let x = if style.float == FloatVal::Left {
            self.left_intrusion_at(y, height)
        } else {
            self.container_width - self.right_intrusion_at(y, height) - width
        };
        // Relative positioning only moves what is painted.
        placed.x += edge + x + placed.margin.left;
        placed.y += y + placed.margin.top;
        self.add(PlacedFloat { side: style.float, x, y, width, height });
        placed
    }

    /// Find the Y position where a float of `width` can be placed.
    /// Only a float's lower edge can make more space available.
    pub(super) fn find_y_for_float(&self, side: FloatVal, width: i32, height: i32, start_y: i32) -> i32 {
        // Nor may it start above an earlier float (CSS 2, 9.5.1, rule 5).
        let mut y = self.floats.iter().filter(|_| side != FloatVal::None).map(|float| float.y).fold(start_y, i32::max);
        loop {
            if self.available_width_at(y, height) >= width {
                return y;
            }
            // An oversized float without obstacles overflows at this
            // position. Never walk one pixel at a time through tall floats.
            let Some(bottom) = self.floats.iter()
                .filter(|f| f.y < y.saturating_add(height))
                .map(|f| f.y.saturating_add(f.height))
                .filter(|&bottom| bottom > y)
                .min()
            else { return y };
            y = bottom;
        }
    }

    pub(super) fn add(&mut self, pf: PlacedFloat) {
        self.floats.push(pf);
    }
}
