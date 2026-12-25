//! Multi-column layout, https://www.w3.org/TR/css-multicol-1/
//!
//! The content is laid out once as a single tall column. The finished boxes
//! are then broken between lines and blocks and moved to their columns. A
//! block that continues in the next column stays one box around all its parts.

use super::{block, BoxType, LayoutBox};
use crate::{
    dom::{Dom, NodeId},
    style::{rare::ColumnParts, ComputedStyle, Direction, Display, FloatVal, PseudoStyles, TablePart},
    ImageCache,
};
use alloc::vec::Vec;

/// Columns of a container and the room it offers.
#[derive(Clone, Copy)]
pub(super) struct Columns {
    count: i32,
    pub width: i32,
    room: i32,
    gap: i32,
    rtl: bool,
}

pub(super) fn is_container(style: &ComputedStyle) -> bool {
    (style.columns.count > 0 || style.columns.width > 0)
        && matches!(style.display, Display::Block | Display::InlineBlock | Display::FlowRoot | Display::ListItem | Display::TableCell)
        && style.table_part != TablePart::Table
}

impl Columns {
    /// The used values of section 3.4.
    pub fn new(style: &ComputedStyle, room: i32) -> Option<Self> {
        if !is_container(style) {
            return None;
        }
        let ColumnParts { count, width, zero_gap, .. } = *style.columns;
        let gap = match style.used_column_gap(room) {
            0 if !zero_gap && style.columns.gap_pct == 0 => style.font_size.px(),
            gap => gap,
        };
        let fitting = if width > 0 { ((room + gap) / (width + gap)).max(1) } else { i32::MAX };
        let count = if count > 0 { fitting.min(count) } else { fitting };
        let width = ((room - (count - 1).saturating_mul(gap)) / count).max(0);
        Some(Self { count, width, room, gap, rtl: style.direction == Direction::Rtl })
    }

    /// Left edge of a column, measured from the first one.
    fn left(&self, column: usize) -> i32 {
        let step = |column: i32| (column as i64 * i64::from(self.room + self.gap) / i64::from(self.count)) as i32;
        if self.rtl { step(self.count - 1 - column as i32) } else { step(column as i32) }
    }
}

/// A part of the content that stays in one column.
#[derive(Clone, Copy)]
struct Piece {
    top: i32,
    bottom: i32,
    /// No break between this part and the one before it.
    joined: bool,
    /// A break in any case.
    forced: bool,
}

struct Flow<'a> {
    dom: &'a Dom,
    styles: &'a [ComputedStyle],
    /// Decorated boxes up to this height are not broken, as their background
    /// and border would not follow the parts.
    whole: i32,
}

impl Flow<'_> {
    fn style(&self, bx: &LayoutBox) -> Option<&ComputedStyle> {
        bx.node_id.and_then(|id| self.styles.get(id))
    }

    fn breaks_inside(&self, bx: &LayoutBox) -> bool {
        if bx.children.is_empty() || !matches!(bx.box_type, BoxType::Block | BoxType::Anonymous)
            || bx.text.is_some() || bx.image_src.is_some() || bx.form_field.is_some() || bx.overflow_hidden
        {
            return false;
        }
        let decorated = bx.bg_color != 0 || bx.border_width > 0 || bx.list_marker.is_some();
        if decorated && bx.height <= self.whole {
            return false;
        }
        self.style(bx).is_none_or(|style| {
            matches!(style.display, Display::Block | Display::FlowRoot | Display::ListItem | Display::Contents)
                && style.table_part == TablePart::None
                && style.float == FloatVal::None
                && !style.columns.keep_together
                && !is_container(style)
                && !bx.is_out_of_flow
        })
    }

    /// Collect the parts of the boxes. `top` is where their parent starts.
    fn gather(&self, boxes: &[LayoutBox], top: i32, pieces: &mut Vec<Piece>) {
        let is_line = |bx: Option<&LayoutBox>| bx.is_some_and(|bx| bx.box_type == BoxType::LineBox);
        let (mut joined, mut forced) = (false, false);
        for (at, bx) in boxes.iter().enumerate() {
            if bx.is_out_of_flow {
                continue;
            }
            let from = pieces.len();
            let start = top + bx.y;
            if self.breaks_inside(bx) {
                self.gather(&bx.children, start, pieces);
            }
            let end = start + bx.height;
            if pieces.len() == from {
                pieces.push(Piece { top: start, bottom: end, joined: false, forced: false });
            }
            let last = pieces.len() - 1;
            pieces[from].top = pieces[from].top.min(start);
            pieces[last].bottom = pieces[last].bottom.max(end);
            // Two lines stay together at the start and at the end.
            let line = |offset: isize| is_line(at.checked_add_signed(offset).and_then(|at| boxes.get(at)));
            pieces[from].joined |= joined || line(0) && line(-1) && (!line(-2) || !line(1));
            pieces[from].forced |= forced;
            (joined, forced) = (false, false);
            if let Some(style) = self.style(bx).filter(|_| !is_line(Some(bx))) {
                pieces[from].joined |= style.columns.avoid_before;
                pieces[from].forced |= style.columns.break_before;
                (joined, forced) = (style.columns.avoid_after, style.columns.break_after);
            }
        }
    }

    /// Move a box from its place at `top` in the single column to the parts of
    /// the row. `moved` is how far its parent has gone already.
    fn shift(&self, bx: &mut LayoutBox, top: i32, moved: (i32, i32), row: &Row) {
        let (first, last) = (row.column(top), row.column(top.max(top + bx.height - 1)));
        let own = row.offset(first);
        if first == last || !self.breaks_inside(bx) {
            bx.x += own.0 - moved.0;
            bx.y += own.1 - moved.1;
            return;
        }
        let lefts = (first..=last).map(|column| row.offset(column).0);
        let (left, right) = lefts.fold((i32::MAX, i32::MIN), |(low, high), x| (low.min(x), high.max(x)));
        let own = (left, row.top - top);
        for child in bx.children.iter_mut().filter(|child| !child.is_out_of_flow) {
            self.shift(child, top + child.y, own, row);
        }
        bx.x += own.0 - moved.0;
        bx.y += own.1 - moved.1;
        bx.width += right - left;
        bx.height = row.height;
    }
}

/// Content between two elements that span all columns.
struct Row<'a> {
    columns: &'a Columns,
    /// Where each column begins in the single column.
    starts: Vec<i32>,
    /// Upper edge of the columns.
    top: i32,
    height: i32,
}

impl Row<'_> {
    fn column(&self, y: i32) -> usize {
        self.starts.partition_point(|&start| start <= y).max(1) - 1
    }

    fn offset(&self, column: usize) -> (i32, i32) {
        (self.columns.left(column), self.top - self.starts[column])
    }
}

/// The starts of the columns when each is at most `height` tall.
fn fill(groups: &[Piece], from: i32, height: i32) -> Vec<i32> {
    let mut starts = alloc::vec![from];
    for (at, group) in groups.iter().enumerate().skip(1) {
        let start = starts[starts.len() - 1];
        if groups[at].forced || group.bottom - start > height {
            starts.push(group.top);
        }
    }
    starts
}

/// Parts that no break can separate, from top to bottom.
fn group(mut pieces: Vec<Piece>) -> Vec<Piece> {
    pieces.sort_by_key(|piece| piece.top);
    let mut groups: Vec<Piece> = Vec::new();
    for piece in pieces {
        match groups.last_mut() {
            Some(last) if piece.top < last.bottom || piece.joined && !piece.forced => last.bottom = last.bottom.max(piece.bottom),
            _ => groups.push(piece),
        }
    }
    groups
}

/// Distribute the content of `bx` and return where it ends. `bottom` is the
/// end of the single column, `limit` a given height of the content.
pub(super) fn distribute(
    dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, images: &ImageCache, viewport_w: i32,
    bx: &mut LayoutBox, node: NodeId, columns: &Columns, bottom: i32, limit: Option<i32>,
) -> i32 {
    let parts = &styles[node].columns;
    let edge = bx.border_top_width + bx.padding.top;
    let left = bx.border_left_width + bx.padding.left;
    let spans = |bx: &LayoutBox| !bx.is_out_of_flow
        && bx.node_id.and_then(|id| styles.get(id)).is_some_and(|style| style.columns.span_all && style.float == FloatVal::None);
    let flow = Flow { dom, styles, whole: (bottom - edge) / columns.count };
    let mut boxes = core::mem::take(&mut *bx.children);
    let mut rules = Vec::new();
    // Where the next row starts in the single column and in the result.
    let (mut source, mut target) = (edge, edge);
    let mut from = 0;
    while from < boxes.len() {
        let to = boxes[from..].iter().position(spans).map_or(boxes.len(), |at| from + at);
        let flowing = |boxes: &[LayoutBox], at: Option<usize>| at.map_or((0, 0), |at| (boxes[at].margin.top, boxes[at].margin.bottom));
        let first = flowing(&boxes, (from..to).find(|&at| !boxes[at].is_out_of_flow)).0;
        let last_margin = flowing(&boxes, (from..to).rev().find(|&at| !boxes[at].is_out_of_flow)).1.max(0);
        let mut pieces = Vec::new();
        flow.gather(&boxes[from..to], 0, &mut pieces);
        let groups = group(pieces);
        if let Some(last) = groups.last() {
            // The margins around a spanning element are its own.
            if from > 0 {
                source = groups[0].top - first;
            }
            let total = (last.bottom - source).max(0);
            let end = if to == boxes.len() { bottom } else { last.bottom + last_margin };
            let limit = limit.map(|limit| (limit - (target - edge)).max(1));
            let height = match limit {
                Some(limit) if parts.fill_auto => limit,
                _ => {
                    // The least height that needs no further columns, but at
                    // least an equal share of everything.
                    let most = fill(&groups, source, total).len().max(columns.count as usize);
                    let share = (end - source).max(0) / columns.count;
                    let (mut low, mut high) = (share.min(total), total);
                    while low < high {
                        let middle = (low + high) / 2;
                        if fill(&groups, source, middle).len() <= most { high = middle } else { low = middle + 1 }
                    }
                    high.max(share).min(limit.unwrap_or(i32::MAX))
                }
            };
            let starts = fill(&groups, source, height);
            let mut row = Row { columns, starts, top: target, height };
            for group in &groups {
                row.height = row.height.max(group.bottom - row.starts[row.column(group.top)]);
            }
            for child in boxes[from..to].iter_mut().filter(|child| !child.is_out_of_flow) {
                flow.shift(child, child.y, (0, 0), &row);
            }
            if parts.rule.width > 0 {
                for column in 1..row.starts.len().min(columns.count as usize) {
                    let (a, b) = (columns.left(column - 1), columns.left(column));
                    let mut rule = LayoutBox::new(None, BoxType::Block);
                    rule.x = left + a.max(b) - (columns.gap + parts.rule.width) / 2;
                    rule.y = target;
                    (rule.width, rule.height) = (parts.rule.width, limit.unwrap_or(row.height));
                    rule.border_width = parts.rule.width;
                    rule.border_left_width = parts.rule.width;
                    rule.border_left_color = parts.rule.color;
                    rule.border_left_style = parts.rule.style;
                    rules.push(rule);
                }
            }
            target += row.height;
        }
        if let Some(spanner) = boxes.get_mut(to) {
            let Some(id) = spanner.node_id else { break };
            *spanner = block::build_block_internal(
                flow.dom, styles, pseudo, id, columns.room, images, viewport_w, 0, 0, None, None, None, None, None,
            );
            spanner.x += left + spanner.margin.left;
            spanner.y += target + spanner.margin.top;
            target += spanner.margin.top + spanner.height + spanner.margin.bottom;
        }
        from = to + 1;
    }
    boxes.append(&mut rules);
    *bx.children = boxes;
    target
}

#[cfg(test)]
pub(super) mod tests {
    use crate::WebView;
    use alloc::string::String;

    /// Places of all elements with an id, `x,y,width,height`.
    pub(in crate::layout) fn places(html: &str) -> String {
        let mut view = WebView::new_headless(620, 400);
        view.set_html(&alloc::format!(
            "<!DOCTYPE html><style>body{{margin:0;font:16px/20px Arial}}.b{{height:30px;margin-bottom:10px;background:red}}\
             ul{{margin:0;padding:0 0 0 20px}}</style>{html}"
        ));
        view.eval_js_for_devtools(
            "[...document.querySelectorAll('[id]')].map(e=>{var r=e.getBoundingClientRect();\
             return [r.x,r.y,r.width,r.height].join()}).join(' ')",
        );
        String::from(view.js_console().last().unwrap().trim_start_matches("< "))
    }

    #[test]
    fn blocks_are_balanced_between_columns() {
        assert_eq!(places("<div id=k style='column-width:200px'><div class=b id=a></div><div class=b></div><div class=b id=b></div><div class=b id=c></div></div>"),
            "0,0,620,80 0,0,302,30 318,0,302,30 318,40,302,30");
        assert_eq!(places("<div style='columns:4 100px;direction:rtl'><div class=b id=a></div><div class=b id=b></div></div>"),
            "477,0,143,30 318,0,143,30");
        assert_eq!(places("<div style='columns:2;column-gap:0'><div class=b id=a></div><div class=b id=b></div></div>"),
            "0,0,310,30 310,0,310,30");
    }

    #[test]
    fn breaks_can_be_forced_and_avoided() {
        assert_eq!(places("<div id=k style='columns:2'><ul id=u><li id=a>1<li>2<li>3<li id=b style='break-before:column'>4<li id=c>5</ul></div>"),
            "0,0,620,60 0,0,620,60 20,0,282,20 338,0,282,20 338,20,282,20");
        assert_eq!(places("<div id=k style='columns:2'><div id=a style='break-inside:avoid'><div class=b></div><div class=b></div><div class=b></div></div><div class=b id=b></div></div>"),
            "0,0,620,110 0,0,302,110 318,0,302,30");
    }

    #[test]
    fn an_element_can_span_all_columns() {
        assert_eq!(places("<div id=k style='columns:2'><div class=b id=a></div><div class=b id=b></div><h2 id=c style='column-span:all;margin:10px 0'>x</h2><div class=b id=d></div><div class=b id=e></div></div>"),
            "0,0,620,120 0,0,302,30 318,0,302,30 0,50,620,20 0,80,302,30 318,80,302,30");
    }

    #[test]
    fn a_given_height_is_filled_column_by_column() {
        assert_eq!(places("<div id=k style='columns:3;column-gap:10px;height:75px;column-fill:auto'><div class=b id=a></div><div class=b id=b></div><div class=b id=c></div></div>"),
            "0,0,620,75 0,0,200,30 0,40,200,30 210,0,200,30");
    }

    #[test]
    fn single_lines_are_not_left_alone() {
        // Five lines: three and two.
        assert_eq!(places("<div id=k style='columns:2'><p id=p style='margin:0'>1<br>2<br>3<br>4<br><span id=s>5</span></p></div>").split(' ').next(),
            Some("0,0,620,60"));
    }
}
