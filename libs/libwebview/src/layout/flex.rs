//! Flexbox layout: `layout_flex()` implements the CSS Flexible Box Layout.

use crate::css::deferred::percent_of;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{TablePart, 
    AlignContent, AlignItems, BoxSizing, ComputedStyle, Display, FlexDirection, FlexWrap,
    JustifyContent, Position, PseudoStyles, WhiteSpace,
};
use crate::ImageCache;

use super::block::{
    build_block, build_block_with_forced_outer_height, build_block_with_forced_outer_width,
};
use super::{BoxType, LayoutBox};

struct FlexItem<'a> {
    /// Style of an item made by `::before` or `::after`.
    generated: Option<&'a ComputedStyle>,
    node_id: NodeId,
    /// The consecutive text nodes of an anonymous item.
    text: Vec<NodeId>,
    grow: i32,
    shrink: i32,
    order: i32,
    /// All main sizes include padding, borders and margins.
    main_base: i32,
    minimum: i32,
    maximum: i32,
    /// The automatic minimum is only needed if the item shrinks.
    minimum_pending: bool,
    /// The part of the main size that is not content.
    edges: i32,
    column_available: i32,
    layout: Option<LayoutBox>,
    /// True when the item has `flex-basis: auto`, `width: auto`, and its content
    /// (or a descendant) uses a percentage main-axis size (e.g. a table with
    /// `width: 100%`). Per the CSS Flexbox interop quirk (Mozilla bug 1469649),
    /// such items need a "definite post-flexing main size" so the percentage can
    /// resolve. We achieve this by treating them as `flex-grow: 1` when no other
    /// item in the line has explicit grow.
    needs_definite_main: bool,
}

impl<'a> FlexItem<'a> {
    fn style(&self, styles: &'a [ComputedStyle]) -> &'a ComputedStyle {
        self.generated.unwrap_or(&styles[self.node_id])
    }

    fn clamp(&self, size: i32) -> i32 {
        size.min(self.maximum).max(self.minimum)
    }

    fn hypothetical(&self) -> i32 {
        self.clamp(self.main_base)
    }
}

/// The content-based minimum of an item with `min-width: auto` or
/// `min-height: auto`, https://www.w3.org/TR/css-flexbox-1/#min-size-auto
fn automatic_minimum(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    item: &mut FlexItem,
    is_row: bool,
    images: &ImageCache,
    viewport_w: i32,
    available_width: i32,
    container_height: Option<i32>,
) {
    item.minimum_pending = false;
    let st = &styles[item.node_id];
    let replaced = matches!(
        dom.tag(item.node_id),
        Some(Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Input | Tag::Textarea | Tag::Select)
    );
    let (content, specified) = if is_row {
        let content = super::content_min_width(dom, styles, pseudo, item.node_id, images, viewport_w);
        let percent = |pct: i32| percent_of(available_width, pct);
        let width = st.width
            .or_else(|| st.width_pct.map(percent))
            .or_else(|| st.mixed.width_calc.map(|(px, pct)| px / 100 + percent(pct)));
        let margins = across(st, available_width);
        (content + percent_padding(st, available_width) + margins, width.map(|width| row_outer_width(st, available_width, width) + margins))
    } else {
        let margins = along(st, available_width);
        let layout = item.layout.get_or_insert_with(|| build_block(
            dom, styles, pseudo, item.node_id, item.column_available, images, viewport_w, container_height.unwrap_or(0),
        ));
        let whole = layout.height + layout.margin.top + layout.margin.bottom;
        if st.height.is_none() && st.height_pct.is_none() && st.mixed.height_calc.is_none() || replaced {
            (whole, None)
        } else {
            let content = layout.children.iter().filter(|child| !child.is_out_of_flow)
                .map(|child| child.y + child.height + child.margin.bottom).max()
                .map_or(0, |bottom| bottom + layout.padding.bottom + layout.border_bottom_width + margins);
            (content, Some(whole))
        }
    };
    let minimum = specified.map_or(content, |specified| content.min(specified)).min(item.maximum);
    item.minimum = item.minimum.max(minimum);
}

/// https://www.w3.org/TR/css-flexbox-1/#resolve-flexible-lengths
fn resolve_flexible_lengths(items: &[FlexItem], available: i32) -> Vec<i32> {
    let mut sizes: Vec<i32> = items.iter().map(FlexItem::hypothetical).collect();
    let used: i64 = sizes.iter().map(|&size| size as i64).sum();
    let available = available as i64;
    if used == available {
        return sizes;
    }
    let growing = used < available;
    let factor = |item: &FlexItem| if growing { item.grow.max(0) } else { item.shrink.max(0) } as i64;
    let mut frozen: Vec<bool> = items.iter().zip(&sizes).map(|(item, &size)| {
        factor(item) == 0 || if growing { item.main_base > size } else { item.main_base < size }
    }).collect();
    let mut initial = None;
    while frozen.contains(&false) {
        let taken: i64 = (0..items.len())
            .map(|i| if frozen[i] { sizes[i] } else { items[i].main_base } as i64).sum();
        let mut free = available - taken;
        let initial = *initial.get_or_insert(free);
        let open = || (0..items.len()).filter(|&i| !frozen[i]);
        // Factors are stored in hundredths. Less than one takes only a part.
        let factors: i64 = open().map(|i| factor(&items[i])).sum();
        if factors < 100 {
            let part = initial * factors / 100;
            if part.abs() < free.abs() {
                free = part;
            }
        }
        free = if growing { free.max(0) } else { free.min(0) };
        let weight = |item: &FlexItem| {
            if growing { factor(item) } else { factor(item) * (item.main_base - item.edges).max(0) as i64 }
        };
        let weights: i128 = open().map(|i| weight(&items[i]) as i128).sum();
        // Round the running total, so that the shares add up.
        let (mut passed, mut given, mut violation) = (0i128, 0i64, 0i64);
        let mut targets = Vec::new();
        for i in open() {
            passed += weight(&items[i]) as i128;
            let share = if weights == 0 { 0 } else { (2 * free as i128 * passed + weights).div_euclid(2 * weights) as i64 };
            let wanted = (items[i].main_base as i64 + share - given).clamp(-(1 << 30), 1 << 30) as i32;
            given = share;
            let size = items[i].clamp(wanted);
            violation += size as i64 - wanted as i64;
            targets.push((i, size, size.cmp(&wanted)));
        }
        for (i, size, violated) in targets {
            sizes[i] = size;
            frozen[i] = match violation.signum() {
                0 => true,
                1 => violated.is_gt(),
                _ => violated.is_lt(),
            };
        }
    }
    sizes
}

struct FlexLine {
    start: usize,
    end: usize,
    total_main: i32,
    cross_size: i32, // resolved cross size of this line
}

pub(super) fn push_flex_item_nodes(
    dom: &Dom,
    styles: &[ComputedStyle],
    node_id: NodeId,
    out: &mut Vec<NodeId>,
) {
    let st = &styles[node_id];
    if st.display == Display::None {
        return;
    }
    if matches!(st.position, Position::Absolute | Position::Fixed) {
        return;
    }
    if st.display == Display::Contents && dom.tag(node_id) != Some(Tag::Svg) {
        for &child in &dom.get(node_id).children {
            push_flex_item_nodes(dom, styles, child, out);
        }
        return;
    }
    out.push(node_id);
}

fn round_div_i64(num: i64, den: i64) -> i32 {
    if den == 0 {
        return 0;
    }
    if num >= 0 {
        ((num + den / 2) / den) as i32
    } else {
        ((num - den / 2) / den) as i32
    }
}

fn justify_offset_before_item(
    justify: JustifyContent,
    idx: usize,
    count: usize,
    remaining: i32,
) -> i32 {
    let idx = idx as i64;
    let count = count as i64;
    // Items that do not fit overflow at both edges or at the start. If only
    // the space between them is asked for, they begin at the start.
    let (free, remaining) = (remaining as i64, remaining.max(0) as i64);
    match justify {
        JustifyContent::Stretch | JustifyContent::FlexStart => 0,
        JustifyContent::FlexEnd => free as i32,
        JustifyContent::Center => round_div_i64(free, 2),
        JustifyContent::SpaceBetween => {
            if count > 1 {
                round_div_i64(idx * remaining, count - 1)
            } else {
                0
            }
        }
        JustifyContent::SpaceAround => {
            if count > 0 {
                round_div_i64((2 * idx + 1) * remaining, 2 * count)
            } else {
                0
            }
        }
        JustifyContent::SpaceEvenly => round_div_i64((idx + 1) * remaining, count + 1),
    }
}

/// Resolve the effective align-items for a child (considering align-self).
/// Whether the layout inside a box depends on the height it is given.
fn fills_height(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    dom.tag(node_id).is_some()
        && (matches!(styles[node_id].display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
            || pseudo.children(dom, node_id).iter().any(|&child| styles[child].uses_parent_height()))
}

/// Whether a child is moved by a share of the height. The tallest item needs
/// that as well, although stretching leaves its height alone.
pub(super) fn moves_children(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    dom.tag(node_id).is_some() && pseudo.children(dom, node_id).iter().any(|&child| styles[child].moves_by_parent_height())
}

/// How an item lies across the line. Automatic margins take all free space
/// there, so nothing is left to stretch or align (Flexbox section 8.1).
fn resolve_align(container: AlignItems, item: &ComputedStyle, is_row: bool) -> AlignItems {
    let automatic = if is_row {
        item.margin_top_auto || item.margin_bottom_auto
    } else {
        item.margin_left_auto || item.margin_right_auto
    };
    if automatic { AlignItems::FlexStart } else { item.align_self.unwrap_or(container) }
}

/// Lay out text directly inside a flex container as its anonymous block item.
pub(super) fn anonymous_text(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    run: &[NodeId],
    width: i32,
    images: &ImageCache,
    parent: &ComputedStyle,
    viewport_w: i32,
) -> LayoutBox {
    let mut bx = LayoutBox::new(None, BoxType::Anonymous);
    let lines = super::inline::layout_inline_content(
        dom, styles, pseudo, run, width, 0, images, parent.text_align, parent.line_height, viewport_w,
    );
    for mut line in lines {
        line.y = bx.height;
        bx.height += line.height;
        bx.children.push(line);
    }
    bx.width = width;
    bx
}

/// Whether a text, also one inside inline elements, starts or ends with a
/// space that collapses with its surroundings. None without any content.
fn edge_space(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId, end: bool) -> Option<bool> {
    let style = &styles[id];
    match &dom.nodes[id].node_type {
        NodeType::Text(text) => {
            let text = text.as_bytes();
            let edge = *if end { text.last() } else { text.first() }?;
            let kept = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine);
            Some(!kept && super::is_ascii_ws(edge))
        }
        NodeType::Comment(_) => None,
        NodeType::Element { .. } => {
            if style.display == Display::None || matches!(style.position, Position::Absolute | Position::Fixed) {
                return None;
            }
            let generated = if end { &pseudo.after } else { &pseudo.before };
            if style.display != Display::Inline || generated.get(id).is_some_and(|made| made.is_some()) {
                return Some(false);
            }
            let children = &dom.nodes[id].children;
            let look = |&child: &NodeId| edge_space(dom, styles, pseudo, child, end);
            if end { children.iter().rev().find_map(look) } else { children.iter().find_map(look) }
        }
    }
}

/// Width of a text that only breaks where it must.
pub(super) fn text_max_content(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    run: &[NodeId],
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    let Some(st) = run.first().map(|&id| &styles[id]) else { return 0 };
    super::inline::layout_inline_content(
        dom, styles, pseudo, run, 1_000_000, 0, images, crate::style::TextAlignVal::Left, st.line_height, viewport_w,
    )
    .iter()
    .flat_map(|line| &line.children)
    .map(|run| run.x + run.width)
    .max()
    .unwrap_or(0)
}

fn flex_item_baseline(style: &ComputedStyle, bx: &LayoutBox, is_row: bool) -> i32 {
    let font_baseline = style.font_size.px().max(1) * 4 / 5;
    if is_row {
        super::inline::first_baseline(bx).unwrap_or(font_baseline).max(0)
    } else {
        let size = bx.width.max(0);
        font_baseline.max(0).min(size)
    }
}

fn resolve_intrinsic_width_constraint(raw: i32, containing_w: i32) -> i32 {
    if raw < 0 {
        percent_of(containing_w.max(0), -raw)
    } else {
        raw
    }
}

fn resolve_intrinsic_width_calc(calc: (i32, i32), containing_w: i32) -> i32 {
    let (px100, pct100) = calc;
    px100 / 100 + percent_of(containing_w.max(0), pct100)
}

fn constraint_to_outer_width(style: &ComputedStyle, value: i32, pad_border: i32) -> i32 {
    if matches!(style.box_sizing, BoxSizing::BorderBox) {
        value
    } else {
        value + pad_border
    }
}

/// The limits for a width that comes from the content. The container is not
/// known yet, so percentages do not limit anything
/// (https://www.w3.org/TR/css-sizing-3/#percentage-sizing).
fn limit_content_width(style: &ComputedStyle, width: i32, pad_border: i32) -> i32 {
    let limit = |raw: Option<i32>, calc: Option<(i32, i32)>| match calc {
        Some((px, 0)) => Some(px / 100),
        Some(_) => None,
        None => raw.filter(|&raw| raw >= 0),
    }.map(|limit| constraint_to_outer_width(style, limit, pad_border));
    let max = limit(style.max_width, style.mixed.max_width_calc).unwrap_or(i32::MAX);
    let min = limit(Some(style.min_width).filter(|&min| min != 0), style.mixed.min_width_calc).unwrap_or(0);
    width.min(max).max(min).max(0)
}

pub(super) fn clamp_outer_width(
    style: &ComputedStyle,
    width: i32,
    pad_border: i32,
    containing_w: i32,
) -> i32 {
    let mut out = width.max(0);

    let min_width = style
        .mixed.min_width_calc
        .map(|calc| resolve_intrinsic_width_calc(calc, containing_w))
        .unwrap_or_else(|| resolve_intrinsic_width_constraint(style.min_width, containing_w));
    let max_width = style
        .mixed.max_width_calc
        .map(|calc| resolve_intrinsic_width_calc(calc, containing_w))
        .or_else(|| {
            style
                .max_width
                .map(|value| resolve_intrinsic_width_constraint(value, containing_w))
        });
    if let Some(max_width) = max_width {
        out = out.min(constraint_to_outer_width(style, max_width, pad_border).max(0));
    }

    if min_width != 0 {
        out = out.max(constraint_to_outer_width(style, min_width, pad_border).max(0));
    }
    out
}

/// Check whether a DOM subtree contains a table descendant with a percentage
/// main-axis size (`width: %` for row direction, `height: %` for column).
/// Used to detect flex items that need a "definite post-flexing main size"
/// (CSS Flexbox interop quirk for percentage-sized table descendants).
fn has_percent_sized_table_descendant(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    is_row: bool,
) -> bool {
    // Check this node's children (we don't check the node itself — the caller
    // already verified the flex item has auto main-axis size).
    for &cid in pseudo.children(dom, node_id) {
        let cst = &styles[cid];
        let has_pct = if is_row {
            cst.width_pct.is_some()
        } else {
            cst.height_pct.is_some()
        };
        if has_pct && matches!(dom.tag(cid), Some(Tag::Table)) {
            return true;
        }
        // Recurse into descendants.
        if has_percent_sized_table_descendant(dom, styles, pseudo, cid, is_row) {
            return true;
        }
    }
    false
}

/// Margins of an item on both sides, with percentages of the container.
fn across(st: &ComputedStyle, available: i32) -> i32 {
    let (_, right, _, left) = crate::style::resolve_margins(st, available);
    left + right
}

fn along(st: &ComputedStyle, available: i32) -> i32 {
    let (top, _, bottom, _) = crate::style::resolve_margins(st, available);
    top + bottom
}

/// What percentages add to the padding. Measured content only knows lengths.
fn percent_padding(st: &ComputedStyle, available: i32) -> i32 {
    let padding = super::block::resolve_box_padding(st, available);
    padding.left + padding.right - st.padding_left - st.padding_right
}

// A flex line reserves the outer width. CSS width, basis and limits
// describe the content only unless the item uses border-box sizing.
fn row_outer_width(st: &ComputedStyle, available: i32, width: i32) -> i32 {
    let padding = super::block::resolve_box_padding(st, available);
    let edges = padding.left + padding.right + st.border_left.width + st.border_right.width;
    if st.box_sizing == BoxSizing::BorderBox {
        width.max(edges)
    } else {
        width.max(0).saturating_add(edges)
    }
}

fn column_outer_height(st: &ComputedStyle, available_width: i32, height: i32) -> i32 {
    let padding = super::block::resolve_box_padding(st, available_width);
    let edges = padding.top + padding.bottom + st.border_top.width + st.border_bottom.width;
    if st.box_sizing == BoxSizing::BorderBox {
        height.max(edges)
    } else {
        height.max(0).saturating_add(edges)
    }
}

/// Compute the max-content width of a DOM node by recursively measuring
/// its content without building a full layout.
///
/// For flex items without explicit width (Case E), `build_block` fills
/// available width for block children, so we can't use the built layout
/// box widths.  Instead, measure the natural content extent directly.
pub(super) fn measure_max_content(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    // Out of flow, so it adds nothing to its parent.
    if matches!(styles[node_id].position, Position::Absolute | Position::Fixed) {
        return 0;
    }
    if is_part_of_line(dom, styles, pseudo, node_id) {
        let width = super::whole_pixels(line_part_width(dom, styles, pseudo, node_id, images, viewport_w));
        // An inline element is a box when it is the item of a container.
        return limit_content_width(&styles[node_id], width, super::inline_edges(&styles[node_id]));
    }
    pseudo.reuse.width(node_id, false, viewport_w, || {
        max_content_width(dom, styles, pseudo, node_id, images, viewport_w)
    })
}

/// Texts and the inline elements around them. Their widths add up exactly.
fn is_part_of_line(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    matches!(dom.nodes[node_id].node_type, NodeType::Text(_))
        || styles[node_id].display == Display::Inline
            && has_inline_run(dom, styles, pseudo.children(dom, node_id), false)
}

/// Width of such a part in 1/256 of a pixel, which is also what is kept.
fn line_part_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    pseudo.reuse.width(node_id, false, viewport_w, || {
        content_width_fine(dom, styles, pseudo, node_id, images, viewport_w)
    })
}

/// Whole pixels in the unit of widths that add up.
/// Sizes are whole pixels here. Two items of `calc(50% - 7.68px)` must stay on
/// one line although each of them is rounded up.
fn only_rounded(items: &[FlexItem], styles: &[ComputedStyle], width: i32, over: i32) -> bool {
    let mut excess = 0i64;
    for item in items {
        let style = item.style(styles);
        let Some((px, share)) = style.mixed.width_calc.filter(|calc| !crate::css::deferred::is_expression(calc.1)) else { continue };
        let exact = px as i64 * 100 + width as i64 * share as i64;
        excess += (percent_of(width, share) as i64 + px as i64 / 100) * 10_000 - exact;
    }
    // The gaps are rounded as well, by at most half a pixel each.
    excess > 0 && excess + (items.len() as i64 - 1) * 5_000 >= over as i64 * 10_000
}

fn fine(pixels: i32) -> i32 {
    pixels.saturating_mul(super::FINE)
}

/// The width the box itself would like, also for a positioned box that adds
/// nothing to its parent.
/// What an item adds to the width of its row: its content, limited by the
/// basis where the item may not shrink or grow (CSS Flexbox, section 9.9).
pub(super) fn with_basis(style: &ComputedStyle, content: i32) -> i32 {
    let Some(basis) = style.flex_basis.filter(|_| style.flex_basis_pct.is_none() && style.mixed.flex_basis_calc.is_none()) else {
        return content;
    };
    let edges = super::inline_edges(style);
    let basis = if style.box_sizing == BoxSizing::BorderBox { basis.max(edges) } else { basis.saturating_add(edges) };
    let mut width = content;
    if style.flex_shrink == 0 {
        width = width.max(basis);
    }
    // Other items are at least as wide as their content.
    if style.flex_grow == 0 && (!style.min_width_auto || style.scrolls()) {
        width = width.min(basis);
    }
    limit_content_width(style, width, edges)
}

pub(super) fn max_content_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    let width = unlimited_content_width(dom, styles, pseudo, node_id, images, viewport_w);
    limit_content_width(&styles[node_id], width, super::inline_edges(&styles[node_id]))
}

/// The same before `min-width` and `max-width` apply. This is what an item
/// starts from when it grows or shrinks.
fn unlimited_content_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    super::whole_pixels(content_width_fine(dom, styles, pseudo, node_id, images, viewport_w))
}

/// In 1/256 of a pixel.
fn content_width_fine(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    let st = &styles[node_id];

    match super::table::part(st) {
        TablePart::Table => return fine(super::table::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w, false)),
        TablePart::Column | TablePart::ColumnGroup => return 0,
        _ => {}
    }

    // Explicit width → use it. Tables combine that of a cell with its content.
    if let Some(w) = st.width.filter(|_| super::takes_width(dom, styles, pseudo, node_id)) {
        if w >= 0 && st.table_part != TablePart::Cell {
            let pad_border = super::inline_edges(st);
            // Padding and borders remain even if the box is meant to be smaller.
            let outer_w = if matches!(st.box_sizing, BoxSizing::BorderBox) {
                w.max(pad_border)
            } else {
                w + pad_border
            };
            return fine(outer_w);
        }
    }

    if st.display == Display::None {
        return 0;
    }

    // CSS Sizing §5.1: If box has a definite size in block axis and an aspect
    // ratio, the inline size is computed from the block size × aspect ratio.
    if st.aspect_ratio > 0 {
        if let Some(h) = st.height {
            let pad_border = super::inline_edges(st);
            return fine(super::replaced::ratio_width(st, h) + pad_border);
        }
    }

    if let Some(w) = super::intrinsic_form_control_width(dom, styles, node_id, false) {
        let pad_border = st.padding_left + st.padding_right
            + st.border_left.width + st.border_right.width;
        return fine(w);
    }

    let pad_border = super::inline_edges(st);

    if super::contains_inline_size(st) {
        return fine(pad_border);
    }

    // Text node → measure text width.
    if let crate::dom::NodeType::Text(ref text) = dom.nodes[node_id].node_type {
        if super::is_inside_svg(dom, node_id) {
            return 0;
        }
        let shown = super::shown_text(text, st);
        let measured = super::trim_leading_ascii_ws(&shown);
        if measured.is_empty() {
            return 0;
        }
        if matches!(st.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine) {
            return fine(text_max_content(dom, styles, pseudo, &[node_id], images, viewport_w));
        }
        let fs = st.font_size;
        let bold = st.font_weight.is_bold();
        let italic = matches!(st.font_style, crate::style::FontStyleVal::Italic);
        let custom_font_id = st
            .font_family
            .as_ref()
            .and_then(|family| crate::lookup_web_font_variant(family, st.font_cut(), italic))
            .unwrap_or(0);
        let tw = super::collapsed_text_width_fine(
            measured,
            fs,
            custom_font_id,
            bold,
            italic,
            st.letter_spacing,
            st.word_spacing,
        );
        return tw + fine(pseudo.letters.extra_width(node_id, st, images, viewport_w));
    }

    if matches!(dom.tag(node_id), Some(Tag::Img | Tag::Svg | Tag::Canvas | Tag::Iframe | Tag::Video)) || dom.has_tag_name(node_id, "a-img") {
        return fine(super::replaced_max_content(dom, styles, node_id, st, images));
    }

    let children = pseudo.children(dom, node_id);
    if matches!(st.display, Display::Grid | Display::InlineGrid) {
        let width = super::grid::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w, false);
        return fine(width.saturating_add(pad_border));
    }

    let is_flex = matches!(st.display, Display::Flex | Display::InlineFlex);
    let is_row = is_flex
        && matches!(
            st.flex_direction,
            crate::style::FlexDirection::Row | crate::style::FlexDirection::RowReverse
        );

    // Mixed flow generates anonymous blocks around each run of inline
    // siblings. Measure each run unwrapped, then take the widest block.
    let mixed = matches!(st.display, Display::Block | Display::InlineBlock | Display::FlowRoot | Display::TableCell);
    if !is_flex && has_inline_run(dom, styles, children, mixed) {
        let mut widest = 0i32;
        let generated = |ps: &ComputedStyle| fine(super::inline::generated_text_width(&super::block::without_shares(ps), viewport_w, images, viewport_w));
        let made = |made: &'_ [Option<alloc::sync::Arc<ComputedStyle>>]| made.get(node_id).and_then(|made| made.clone());
        let (before, after) = (made(&pseudo.before), made(&pseudo.after));
        let width_if = |made: &Option<alloc::sync::Arc<ComputedStyle>>, floats: bool| made.as_deref()
            .filter(|ps| super::block::is_floated(ps) == floats).map_or(0, generated);
        let mut total = width_if(&before, false) + fine(super::markers::inside_width(dom, pseudo, node_id, st));
        // Belongs to the first line.
        let mut indent = if super::is_block_container(dom, styles, pseudo, node_id) { fine(st.text_indent) } else { 0 };
        // The text measurement drops the spaces at either end of a
        // text node. One such space survives between inline siblings.
        // Hold it until the next in-flow contribution is known.
        let mut pending_space = None;
        // Floats stand beside the line.
        let mut floats = width_if(&before, true) + width_if(&after, true);
        for &cid in children {
            let cst = &styles[cid];
            if cst.display == Display::None {
                continue;
            }
            if matches!(cst.position, Position::Absolute | Position::Fixed) {
                continue;
            }
            if matches!(dom.get(cid).node_type, NodeType::Comment(_)) {
                continue;
            }
            if edge_space(dom, styles, pseudo, cid, false) == Some(true) {
                pending_space.get_or_insert(cid);
            }
            if matches!(&dom.nodes[cid].node_type, NodeType::Text(text) if text.bytes().all(super::is_ascii_ws)) {
                continue;
            }
            let trailing = edge_space(dom, styles, pseudo, cid, true) == Some(true);
            let own = if is_part_of_line(dom, styles, pseudo, cid) {
                line_part_width(dom, styles, pseudo, cid, images, viewport_w)
            } else {
                fine(measure_max_content(dom, styles, pseudo, cid, images, viewport_w))
            };
            let contribution = own.saturating_add(fine(cst.margin_left + cst.margin_right));
            if cst.float != crate::style::FloatVal::None {
                if cst.clear != crate::style::ClearVal::None {
                    widest = widest.max(floats);
                    floats = 0;
                }
                floats = floats.saturating_add(contribution.max(0));
                continue;
            }
            if dom.tag(cid) == Some(Tag::Br) {
                widest = widest.max(total.saturating_add(floats).saturating_add(core::mem::take(&mut indent)));
                (total, floats, pending_space) = (0, 0, None);
                continue;
            }
            if matches!(dom.get(cid).node_type, NodeType::Element { .. })
                && !inline_fragment(cst.display)
            {
                if total > 0 {
                    total = total.saturating_add(core::mem::take(&mut indent));
                }
                widest = widest.max(total.saturating_add(floats)).max(contribution);
                pending_space = None;
                floats = 0;
                total = 0;
                continue;
            }
            if contribution > 0 && total > 0 {
                total += pending_space.take().map_or(0, |id| space_width(&styles[id]));
            }
            total += contribution;
            if contribution > 0 {
                pending_space = trailing.then_some(cid);
            }
        }
        if let Some(after) = after.as_deref().filter(|ps| !super::block::is_floated(ps)) {
            let width = generated(after);
            // Its own first space takes the place of the one before it.
            if width > 0 && total > 0 && !after.generated.content.as_deref().is_some_and(|text| text.starts_with(' ')) {
                total += pending_space.map_or(0, |id| space_width(&styles[id]));
            }
            total += width;
        }
        if total > 0 {
            total = total.saturating_add(indent);
        }
        return widest.max(total.saturating_add(floats)).saturating_add(fine(pad_border));
    }

    // Boxes of generated content that stand beside or above the children.
    let generated = [&pseudo.before, &pseudo.after].map(|made| {
        let ps = made.get(node_id)?.as_deref().filter(|ps| super::block::generates_box(ps))?;
        Some(super::block::generated_outer_width(&super::block::without_shares(ps), viewport_w, images, viewport_w) + ps.margin_left + ps.margin_right)
    });

    // Flex container → sum of children's max-content widths + gaps.
    if is_row {
        let gap = st.column_gap;
        let legend = super::rendered_legend(dom, styles, children, node_id);
        let mut count = generated.iter().flatten().count() as i32;
        let mut total = generated.iter().flatten().sum::<i32>() + gap * (count - 1).max(0);
        for &cid in children {
            let cst = &styles[cid];
            if cst.display == Display::None || Some(cid) == legend {
                continue;
            }
            if matches!(cst.position, Position::Absolute | Position::Fixed) {
                continue;
            }
            if matches!(&dom.get(cid).node_type, NodeType::Comment(_))
                || matches!(&dom.get(cid).node_type, NodeType::Text(t) if t.bytes().all(super::is_ascii_ws))
                || (dom.tag(cid) == Some(Tag::Input)
                    && dom.attr(cid, "type").is_some_and(|s| s.eq_ignore_ascii_case("hidden")))
            {
                continue;
            }
            // Even a zero-width item contributes its margins and creates a
            // gap. Omitting these shrinks neighboring buttons in nested rows.
            let cw = with_basis(cst, measure_max_content(dom, styles, pseudo, cid, images, viewport_w));
            if count > 0 {
                total += gap;
            }
            total += cw + cst.margin_left + cst.margin_right;
            count += 1;
        }
        let above = legend.map_or(0, |id| measure_max_content(dom, styles, pseudo, id, images, viewport_w));
        return fine(total.max(above) + pad_border);
    }

    // Float rows inside shrink-to-fit containers (classic nav bars, clearfix
    // grids) contribute their natural row width, not just the widest floated
    // child. Without this, a floated `<ul>` with floated `<li>` children
    // shrinks to one menu item and stacks the whole navigation vertically.
    let mut floated_row_w = 0i32;
    // Block/column container → max of children's max-content widths.
    let mut max_w = generated.iter().flatten().copied().max().unwrap_or(0);
    for &cid in children {
        let cst = &styles[cid];
        if cst.display == Display::None {
            continue;
        }
        if matches!(cst.position, Position::Absolute | Position::Fixed) {
            continue;
        }
        let cw = measure_max_content(dom, styles, pseudo, cid, images, viewport_w)
            + cst.margin_left
            + cst.margin_right;
        if cst.clear != crate::style::ClearVal::None {
            max_w = max_w.max(floated_row_w);
            floated_row_w = 0;
        }
        if cst.float != crate::style::FloatVal::None {
            floated_row_w += cw.max(0);
        } else if cw > 0 {
            // A box with its own formatting context stands beside the floats.
            let beside = super::establishes_block_formatting_context(cst);
            max_w = max_w.max(if beside { floated_row_w + cw } else { floated_row_w });
            floated_row_w = 0;
        }
        if cw > max_w {
            max_w = cw;
        }
    }
    if floated_row_w > max_w {
        max_w = floated_row_w;
    }
    fine(max_w + pad_border)
}

/// In 1/256 of a pixel.
fn space_width(style: &ComputedStyle) -> i32 {
    let italic = super::is_italic(style);
    let font = style.font_family.as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic))
        .unwrap_or(0);
    super::measure_text_fine(" ", style.font_size, font, super::is_bold(style), italic).0
        + super::letter_spacing_fine(style.letter_spacing, " ") + fine(style.word_spacing)
}

pub(super) fn inline_fragment(display: Display) -> bool {
    matches!(
        display,
        Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::Contents
    )
}

fn has_inline_run(dom: &Dom, styles: &[ComputedStyle], children: &[NodeId], mixed: bool) -> bool {
    let mut saw_inline = false;
    for &cid in children {
        let st = &styles[cid];
        if st.display == Display::None {
            continue;
        }
        if matches!(st.position, Position::Absolute | Position::Fixed) {
            continue;
        }
        if st.float != crate::style::FloatVal::None {
            continue;
        }
        match &dom.get(cid).node_type {
            NodeType::Comment(_) => continue,
            NodeType::Text(text) => saw_inline |= !text.bytes().all(super::is_ascii_ws),
            NodeType::Element { .. } if inline_fragment(st.display) => saw_inline = true,
            NodeType::Element { .. } if !mixed => return false,
            _ => {}
        }
    }
    saw_inline
}

/// Lay out children as a flex container and return the total height consumed.
pub fn layout_flex(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    available_width: i32,
    parent_height: i32,
    parent: &mut LayoutBox,
    images: &ImageCache,
    viewport_w: i32,
    container_height_hint: Option<i32>,
) -> i32 {
    let mut placed: Vec<(usize, &ComputedStyle)> = Vec::new();
    let parent_style_idx = parent.node_id.unwrap_or(0);
    let parent_style = &styles[parent_style_idx];
    let direction = parent_style.flex_direction;
    let wrap = parent_style.flex_wrap;
    let justify = parent_style.justify_content;
    let align = parent_style.align_items;
    let align_content = parent_style.align_content;
    let col_gap = parent_style.used_column_gap(available_width);

    let is_row = matches!(direction, FlexDirection::Row | FlexDirection::RowReverse);
    let is_reverse = matches!(
        direction,
        FlexDirection::RowReverse | FlexDirection::ColumnReverse
    );
    // §9.2 Step 1: Determine available main space.
    // For row flex: available_width is the container's content width.
    // For column flex: resolve height against a definite containing-block height.
    let definite_container_height = if let Some(h) = container_height_hint {
        Some(h)
    } else if let Some(h) = parent_style.height {
        Some(h)
    } else if let Some(pct) = parent_style.height_pct {
        if pct > 0 && parent_height > 0 {
            Some(percent_of(parent_height, pct))
        } else {
            None
        }
    } else if let Some((px100, pct100)) = parent_style.mixed.height_calc {
        let px_part = px100 / 100;
        let pct_part = if parent_height > 0 {
            percent_of(parent_height, pct100)
        } else {
            0
        };
        Some(px_part + pct_part)
    } else if matches!(parent_style.position, Position::Absolute | Position::Fixed)
        && parent_style.top.is_some()
        && parent_style.bottom_offset.is_some()
        && parent_height > 0
    {
        // CSS §10.6.4: absolute with top+bottom and height:auto → cb_height - top - bottom.
        let t = parent_style.top.unwrap_or(0);
        let b = parent_style.bottom_offset.unwrap_or(0);
        let h = (parent_height - t - b).max(0);
        if h > 0 {
            Some(h)
        } else {
            None
        }
    } else {
        None
    };

    // `min-height` still matters for free-space distribution, but it does not
    // make percentage heights on children definite on its own.
    let main_size = if is_row {
        available_width
    } else if let Some(h) = definite_container_height {
        h
    } else {
        0
    };

    // Collect visible flex items.
    // Per spec §4: each in-flow child becomes a flex item.
    // Skip hidden inputs (they generate no box).
    let mut items: Vec<FlexItem> = Vec::new();
    let mut flex_item_nodes = Vec::new();
    for &cid in child_ids {
        push_flex_item_nodes(dom, styles, cid, &mut flex_item_nodes);
    }

    let mut text_run_open = false;
    for cid in flex_item_nodes {
        let st = &styles[cid];
        // CSS Flexbox §4: text nodes containing only whitespace do NOT generate
        // anonymous flex items (they are treated as `display: none`).
        if matches!(dom.get(cid).node_type, NodeType::Comment(_)) {
            continue;
        }
        // Consecutive text shares one item, so the space between survives.
        if let NodeType::Text(ref s) = dom.get(cid).node_type {
            if let Some(item) = items.last_mut().filter(|item| text_run_open && !item.text.is_empty()) {
                item.text.push(cid);
                continue;
            }
            if s.bytes().all(super::is_ascii_ws) {
                continue;
            }
        }
        text_run_open = matches!(dom.get(cid).node_type, NodeType::Text(_));
        // Skip <input type="hidden"> — generates no box.
        if dom.tag(cid) == Some(Tag::Input) {
            if dom.attr(cid, "type").unwrap_or("") == "hidden" {
                continue;
            }
        }
        // Detect "needs definite main size" quirk: flex item with auto basis,
        // auto main-axis size, no explicit grow, but contains a table descendant
        // with a percentage main-axis size. Per CSS Flexbox interop, such items
        // should be sized so table percentages can resolve (Mozilla bug 1469649).
        // Keep this table-scoped: common controls such as `.nav_btn { width:100% }`
        // inside auto-sized flex items must not absorb all remaining free space.
        let needs_definite_main = st.flex_basis.is_none()
            && st.flex_basis_pct.is_none()
            && st.mixed.flex_basis_calc.is_none()
            && (if is_row {
                st.width.is_none() && st.width_pct.is_none() && st.mixed.width_calc.is_none()
            } else {
                st.height.is_none() && st.height_pct.is_none() && st.mixed.height_calc.is_none()
            })
            && st.flex_grow == 0
            && has_percent_sized_table_descendant(dom, styles, pseudo, cid, is_row);

        items.push(FlexItem {
            generated: None,
            node_id: cid,
            text: if text_run_open { alloc::vec![cid] } else { Vec::new() },
            grow: st.flex_grow,
            shrink: st.flex_shrink,
            order: st.order,
            main_base: 0,
            minimum: 0,
            maximum: i32::MAX,
            minimum_pending: false,
            edges: 0,
            column_available: available_width,
            layout: None,
            needs_definite_main,
        });
    }

    // Generated content takes part like a child at either end (section 4).
    for (first, made) in [(true, &pseudo.before), (false, &pseudo.after)] {
        let Some(ps) = parent.node_id.and_then(|id| made.get(id)?.as_deref())
            .filter(|ps| super::block::generates_box(ps)) else { continue };
        let item = FlexItem {
            generated: Some(ps),
            node_id: parent_style_idx,
            text: Vec::new(),
            grow: ps.flex_grow,
            shrink: ps.flex_shrink,
            order: ps.order,
            main_base: 0,
            minimum: 0,
            maximum: i32::MAX,
            minimum_pending: false,
            edges: 0,
            column_available: available_width,
            layout: None,
            needs_definite_main: false,
        };
        if first { items.insert(0, item) } else { items.push(item) }
    }

    // Sort by order.
    items.sort_by(|a, b| a.order.cmp(&b.order));

    // Phase 1: Determine the flex base size of each item (CSS Flexbox §9.2 Step 2).
    //
    // Per spec: flex-basis:auto + width:auto → used flex basis = max-content size.
    // max-content = the width when text never wraps (natural content width).
    // We approximate this by laying out with a large available width, then
    // using the actual content extent as the base size.
    //
    // Text nodes (anonymous flex items) are measured directly via text measurement.
    let parent_font_size = parent_style.font_size;
    let parent_bold = parent_style.font_weight.is_bold();
    let parent_italic = matches!(parent_style.font_style, crate::style::FontStyleVal::Italic);
    let parent_color = parent_style.color;
    let parent_custom_font_id = parent_style
        .font_family
        .as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, parent_style.font_cut(), parent_italic))
        .unwrap_or(0);

    for item in &mut items {
        // Handle text nodes as anonymous flex items (CSS Flexbox §4).
        let own_text = match &dom.nodes[item.node_id].node_type {
            NodeType::Text(text) if item.generated.is_none() => Some(text),
            _ => None,
        };
        if let Some(text) = own_text {
            if super::is_inside_svg(dom, item.node_id) {
                item.main_base = 0;
                continue;
            }
            if text.bytes().all(super::is_ascii_ws) {
                item.main_base = 0;
                continue;
            }
            let max_content = text_max_content(dom, styles, pseudo, &item.text, images, viewport_w);
            let stretched = !is_row && matches!(align, AlignItems::Stretch);
            let width = if stretched { available_width } else { max_content.min(available_width) }.max(1);
            let text_box = anonymous_text(dom, styles, pseudo, &item.text, width, images, parent_style, viewport_w);
            let measured_h = text_box.height;
            let tw = if stretched { width } else { max_content };
            if is_row {
                item.main_base = tw;
            } else {
                item.main_base = measured_h;
            }
            item.layout = Some(text_box);
            item.minimum = if is_row {
                item.text.iter().map(|&id| super::measure_min_content(dom, styles, pseudo, id, images, viewport_w))
                    .max().unwrap_or(0)
            } else {
                item.main_base
            };
            continue;
        }

        let st = item.style(styles);
        // A non-stretched auto-width column child uses its fit-content
        // width for line layout too. Narrowing only the outer box after
        // layout leaves centered or right-aligned text offset twice.
        if !is_row && st.width.is_none() && st.width_pct.is_none()
            && st.mixed.width_calc.is_none() && !matches!(resolve_align(align, st, is_row), AlignItems::Stretch)
        {
            let fit = match item.generated {
                Some(ps) => super::block::generated_outer_width(ps, available_width, images, viewport_w),
                None => super::filling_width(dom, item.node_id, images, st, available_width, None).unwrap_or_else(
                    || measure_max_content(dom, styles, pseudo, item.node_id, images, viewport_w)),
            };
            item.column_available = fit.saturating_add(across(st, available_width))
                .clamp(0, available_width.max(0));
        }
        let main_margins = if is_row { across(st, available_width) } else { along(st, available_width) };
        let outer = |width| {
            let size = if is_row { row_outer_width(st, available_width, width) } else { column_outer_height(st, available_width, width) };
            size.saturating_add(main_margins)
        };
        // A percentage of an unknown size stands for the content.
        let definite_main = if is_row { Some(available_width) } else { definite_container_height };
        let basis = st.flex_basis.or_else(|| {
            let whole = definite_main?;
            let (px, pct) = st.mixed.flex_basis_calc.or(st.flex_basis_pct.map(|pct| (0, pct)))?;
            Some((px / 100 + percent_of(whole, pct)).max(0))
        });
        if let Some(basis) = basis {
            item.main_base = outer(basis);
        } else if is_row {
            if let Some(w) = st.width {
                item.main_base = outer(w);
            } else if let Some(pct) = st.width_pct {
                item.main_base = outer(percent_of(available_width, pct));
            } else if let Some((px100, pct100)) = st.mixed.width_calc {
                item.main_base = outer(px100 / 100
                    + percent_of(available_width, pct100));
            } else {
                // Case E: flex-basis:auto + width:auto → max-content size.
                // Measure the natural content width by recursively walking the
                // DOM (not via build_block, which fills available_width for
                // block children).
                let mc_w = match item.generated {
                    Some(ps) => super::block::generated_outer_width(ps, available_width, images, viewport_w),
                    None => {
                        let cross = definite_container_height
                            .filter(|_| matches!(resolve_align(align, st, is_row), AlignItems::Stretch));
                        let limited = st.min_width != 0 || st.mixed.min_width_calc.is_some()
                            || st.max_width.is_some() || st.mixed.max_width_calc.is_some();
                        super::filling_width(dom, item.node_id, images, st, available_width, cross).unwrap_or_else(|| {
                            let measure = if limited { unlimited_content_width } else { measure_max_content };
                            measure(dom, styles, pseudo, item.node_id, images, viewport_w)
                        })
                    }
                };
                item.main_base = mc_w + percent_padding(st, available_width) + main_margins;
            }
        } else {
            if let Some(h) = st.height {
                item.main_base = outer(h);
            } else {
                let child_box = if let Some(ps) = item.generated {
                    let width = (item.column_available - across(st, available_width)).max(0);
                    super::block::build_generated_item(ps, width, None, available_width, images, viewport_w)
                } else {
                    build_block(
                        dom,
                        styles,
                        pseudo,
                        item.node_id,
                        item.column_available,
                        images,
                        viewport_w,
                        definite_container_height.unwrap_or(0),
                    )
                };
                item.main_base = child_box.height + child_box.margin.top + child_box.margin.bottom;
                item.layout = Some(child_box);
            }
        }

        // Explicit limits. Percentages of an unknown height do not apply.
        let resolve = |raw: i32, calc: Option<(i32, i32)>| match (calc, definite_main) {
            (Some((px, pct)), Some(whole)) => Some(px / 100 + percent_of(whole, pct)),
            (Some((px, 0)), None) => Some(px / 100),
            (Some(_), None) => None,
            (None, Some(whole)) if raw < 0 => Some(percent_of(whole, -raw)),
            (None, None) if raw < 0 => None,
            _ => Some(raw),
        };
        let (min, min_calc, max, max_calc, min_auto) = if is_row {
            (st.min_width, st.mixed.min_width_calc, st.max_width, st.mixed.max_width_calc, st.min_width_auto)
        } else {
            (st.min_height, st.mixed.min_height_calc, st.max_height, st.mixed.max_height_calc, st.min_height_auto)
        };
        item.edges = outer(0);
        item.minimum = outer(resolve(min, min_calc).unwrap_or(0));
        if max.is_some() || max_calc.is_some() {
            item.maximum = resolve(max.unwrap_or(0), max_calc).map_or(i32::MAX, outer);
        }
        if is_row && item.generated.is_none() {
            let limit = |kind| super::content_size(
                dom, styles, pseudo, item.node_id, images, viewport_w, kind, available_width - main_margins,
            ).saturating_add(main_margins);
            if let Some(kind) = st.max_width_content {
                item.maximum = limit(kind);
            }
            if let Some(kind) = st.min_width_content {
                item.minimum = limit(kind);
            }
        }
        item.minimum_pending = min_auto && !st.scrolls();
        if item.generated.is_some() && core::mem::take(&mut item.minimum_pending)
            && st.generated.content.as_deref().is_some_and(|text| !text.is_empty())
        {
            item.minimum = item.main_base.min(item.maximum);
        }
        // An item may start below its content only with an explicit basis.
        if basis.is_some() && item.minimum_pending {
            automatic_minimum(
                dom, styles, pseudo, item, is_row, images, viewport_w, available_width, definite_container_height,
            );
        }
    }

    // The limits of an auto-sized column, which is as high as its items. They
    // do not provide a definite height for percentage-sized descendants.
    let column_limits = if !is_row && definite_container_height.is_none() {
        let edges = if matches!(parent_style.box_sizing, BoxSizing::BorderBox) {
            parent.padding.top + parent.padding.bottom
                + parent.border_top_width + parent.border_bottom_width
        } else {
            0
        };
        let resolve = |calc| super::block::resolve_definite_block_calc(calc, parent_height);
        let min = parent_style.mixed.min_height_calc.and_then(resolve).unwrap_or(parent_style.min_height);
        let max = parent_style.max_height.filter(|h| *h >= 0)
            .or_else(|| parent_style.mixed.max_height_calc.and_then(resolve))
            .map_or(i32::MAX, |max| (max.max(min) - edges).max(0));
        Some(((min - edges).max(0), max))
    } else {
        None
    };
    let wrap_limit = column_limits.map_or(main_size, |(_, max)| if max == i32::MAX { 0 } else { max });

    // Phase 2: Break into flex lines (if wrapping).
    let row_gap = parent_style.used_row_gap(definite_container_height);
    let gap = if is_row { col_gap } else { row_gap };
    let mut lines: Vec<FlexLine> = Vec::new();
    let mut line_start = 0;
    let mut line_main = 0i32;

    for i in 0..items.len() {
        let item_main = items[i].hypothetical();
        let with_gap = if line_start < i { gap } else { 0 };
        let new_main = line_main + item_main + with_gap;

        let over = new_main.saturating_sub(wrap_limit);
        if wrap != FlexWrap::Nowrap && line_start < i && wrap_limit > 0 && over > 0
            && !(is_row && over <= 2 && only_rounded(&items[line_start..=i], styles, available_width, over))
        {
            lines.push(FlexLine {
                start: line_start,
                end: i,
                total_main: line_main,
                cross_size: 0,
            });
            line_start = i;
            line_main = item_main;
        } else {
            line_main = new_main;
        }
    }
    if line_start < items.len() {
        lines.push(FlexLine {
            start: line_start,
            end: items.len(),
            total_main: line_main,
            cross_size: 0,
        });
    }

    // Phase 3: Resolve flexible lengths and position items.
    let cross_gap = if is_row { row_gap } else { col_gap };
    let bw = parent.border_left_width;
    let mut cross_cursor: i32 = parent.border_top_width + parent.padding.top;
    // For flex-col: track the max vertical (main-axis) extent across all lines.
    // cross_cursor tracks X position for flex-col, NOT height.
    // The container height = bw + padding.top + max_col_main_extent.
    let mut max_col_main: i32 = 0;

    // CSS §9.4: For single-line flex containers with a definite cross-axis size,
    // the line cross size IS the container's inner cross size.
    let single_line = lines.len() == 1 && wrap == FlexWrap::Nowrap;
    let definite_cross: Option<i32> = if is_row {
        // For row flex, cross axis is vertical. Use the resolved definite container height.
        // The layout hint already excludes padding and borders.
        container_height_hint.or_else(|| definite_container_height
            .map(|h| h - parent.padding.top - parent.padding.bottom - parent.border_top_width - parent.border_bottom_width))
            .filter(|&h| h > 0)
    } else {
        Some(available_width - parent.padding.left - parent.padding.right - bw - parent.border_right_width)
            .filter(|&w| w > 0)
    };

    // The least cross size, which is no definite height for descendants.
    let least_height = parent_style.mixed.min_height_calc
        .and_then(|calc| super::block::resolve_definite_block_calc(calc, parent_height))
        .unwrap_or(parent_style.min_height);
    let least_cross = if is_row && least_height > 0 {
        let edges = if matches!(parent_style.box_sizing, BoxSizing::BorderBox) {
            parent.padding.top + parent.padding.bottom + parent.border_top_width + parent.border_bottom_width
        } else {
            0
        };
        least_height - edges
    } else {
        0
    };
    let line_main_size = |line: &FlexLine| column_limits
        .map(|(min, max)| line.total_main.min(max).max(min))
        .unwrap_or(main_size);
    // Main sizes of the items and cross size of each line.
    let mut sized: Vec<(Vec<i32>, i32)> = Vec::with_capacity(lines.len());
    for line in &lines {
        let count = line.end - line.start;
        if count == 0 {
            sized.push((Vec::new(), 0));
            continue;
        }

        // Distribute free space along main axis.
        let total_gaps = gap * (count as i32 - 1).max(0);
        let main_size = line_main_size(line);
        let line_items = &mut items[line.start..line.end];
        // CSS Flexbox interop quirk: items that contain percentage-sized
        // tables take up the free space if nothing else in the line does.
        // See Mozilla bug 1469649.
        if line_items.iter().all(|item| item.grow == 0) {
            for item in line_items.iter_mut().filter(|item| item.needs_definite_main) {
                item.grow = 100;
            }
        }
        if line.total_main > main_size {
            for item in line_items.iter_mut().filter(|item| item.minimum_pending && item.shrink > 0) {
                automatic_minimum(
                    dom, styles, pseudo, item, is_row, images, viewport_w, available_width, definite_container_height,
                );
            }
        }
        let main_sizes = if main_size > 0 || !is_row {
            resolve_flexible_lengths(line_items, main_size - total_gaps)
        } else {
            line_items.iter().map(FlexItem::hypothetical).collect()
        };

        // Re-layout items with resolved sizes.
        let mut cross_max: i32 = if single_line {
            definite_cross.unwrap_or(0)
        } else {
            0
        };
        // Flexbox §9.4: clamp a single line to the container's inner
        // minimum cross size. This is an alignment constraint, not a
        // definite height for resolving percentages on descendants.
        if single_line {
            cross_max = cross_max.max(least_cross);
        }
        for (idx, i) in (line.start..line.end).enumerate() {
            let item_main = main_sizes[idx];
            let st = items[i].style(styles);
            // For row flex, child_avail is the resolved main size minus margins.
            let item_margins = if is_row { across(st, available_width) } else { along(st, available_width) };
            let child_avail = if is_row {
                (item_main - item_margins).max(0)
            } else {
                items[i].column_available
            };
            let forced_child_outer_width = if is_row { Some(child_avail) } else { None };
            let forced_child_outer_height = if is_row {
                None
            } else {
                Some((item_main - item_margins).max(0))
            };

            // §9.4, §9.8: a stretched item in a definite single line
            // supplies the containing height for percentage-sized children.
            // Pass both dimensions to the normal layout pass, rather than
            // recursively re-laying out every descendant after stretching.
            let stretch_height = definite_cross.filter(|_| {
                is_row && single_line && st.height.is_none()
                    && st.height_pct.is_none() && st.mixed.height_calc.is_none() && !st.height_by_content
                    && matches!(resolve_align(align, st, is_row), AlignItems::Stretch)
                    && (dom.tag(items[i].node_id) == Some(Tag::Button)
                        // A nested flex row needs the final cross size while
                        // positioning its children, even with fixed item sizes.
                        || (matches!(st.display, Display::Flex | Display::InlineFlex)
                            && matches!(st.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
                            && matches!(st.align_items, AlignItems::Center | AlignItems::FlexEnd))
                        || pseudo.children(dom, items[i].node_id).iter().any(|&child| styles[child].uses_parent_height()))
            });
            let mut child_box = if let Some(ps) = items[i].generated {
                let width = forced_child_outer_width
                    .unwrap_or((child_avail - across(st, available_width)).max(0));
                super::block::build_generated_item(
                    ps, width, forced_child_outer_height, available_width, images, viewport_w,
                )
            } else if let Some(height) = stretch_height {
                let outer = (height - along(st, available_width)).max(0);
                super::block::build_block_internal(
                    dom, styles, pseudo, items[i].node_id, available_width, images, viewport_w,
                    definite_container_height.unwrap_or(0), 0, None,
                    forced_child_outer_width, Some(outer), None, None,
                )
            } else if let Some(mut existing) = items[i].layout.take() {
                let existing_main = if is_row {
                    existing.width + existing.margin.left + existing.margin.right
                } else {
                    existing.height + existing.margin.top + existing.margin.bottom
                };
                // Re-layout if the resolved size differs from the initial measurement.
                // This is common when flex-grow/shrink changed the size from the
                // max-content base, or when Phase 1 didn't cache a layout.
                if matches!(dom.get(items[i].node_id).node_type, NodeType::Text(_)) {
                    // Anonymous flex text has no child nodes for build_block to
                    // traverse. A shrunk run wraps like any other text.
                    if is_row {
                        if existing.width != item_main {
                            existing = anonymous_text(
                                dom, styles, pseudo, &items[i].text, item_main.max(1), images, parent_style, viewport_w,
                            );
                        }
                        existing.width = item_main.max(0);
                    } else {
                        existing.height = item_main.max(0);
                    }
                    existing
                } else if existing_main != item_main {
                    if let Some(forced_h) = forced_child_outer_height {
                        build_block_with_forced_outer_height(
                            dom,
                            styles,
                            pseudo,
                            items[i].node_id,
                            child_avail,
                            images,
                            viewport_w,
                            definite_container_height.unwrap_or(0),
                            forced_h,
                        )
                    } else if let Some(forced_w) = forced_child_outer_width {
                        build_block_with_forced_outer_width(
                            dom,
                            styles,
                            pseudo,
                            items[i].node_id,
                            available_width,
                            images,
                            viewport_w,
                            definite_container_height.unwrap_or(0),
                            forced_w,
                        )
                    } else {
                        build_block(
                            dom,
                            styles,
                            pseudo,
                            items[i].node_id,
                            child_avail,
                            images,
                            viewport_w,
                            definite_container_height.unwrap_or(0),
                        )
                    }
                } else {
                    existing
                }
            } else {
                // No cached layout (e.g. row-flex items measured at max-content width).
                if let Some(forced_h) = forced_child_outer_height {
                    build_block_with_forced_outer_height(
                        dom,
                        styles,
                        pseudo,
                        items[i].node_id,
                        child_avail,
                        images,
                        viewport_w,
                        definite_container_height.unwrap_or(0),
                        forced_h,
                    )
                } else if let Some(forced_w) = forced_child_outer_width {
                    build_block_with_forced_outer_width(
                        dom,
                        styles,
                        pseudo,
                        items[i].node_id,
                        available_width,
                        images,
                        viewport_w,
                        definite_container_height.unwrap_or(0),
                        forced_w,
                    )
                } else {
                    build_block(
                        dom,
                        styles,
                        pseudo,
                        items[i].node_id,
                        child_avail,
                        images,
                        viewport_w,
                        definite_container_height.unwrap_or(0),
                    )
                }
            };

            // §8.1: Auto margins on flex items are treated as 0 during layout.
            // build_block may have set auto margins for block-centering — reset them.
            // The flex positioning code will distribute auto margins later.
            let st = items[i].style(styles);
            if st.margin_left_auto {
                child_box.margin.left = 0;
            }
            if st.margin_right_auto {
                child_box.margin.right = 0;
            }

            // Force the resolved width for items that grew or shrank.
            if is_row {
                let target_w = (item_main - child_box.margin.left - child_box.margin.right).max(0);
                if items[i].generated.is_some() {
                    child_box.width = target_w;
                } else if child_box.width != target_w {
                    child_box = build_block_with_forced_outer_width(
                        dom,
                        styles,
                        pseudo,
                        items[i].node_id,
                        available_width,
                        images,
                        viewport_w,
                        definite_container_height.unwrap_or(0),
                        target_w,
                    );
                }
            }

            let item_cross = if is_row {
                child_box.height + child_box.margin.top + child_box.margin.bottom
            } else {
                child_box.width + child_box.margin.left + child_box.margin.right
            };

            // A definite size of a single line container is the size of its
            // line; taller items overflow it (Flexbox section 9.4, step 8).
            if item_cross > cross_max && !(single_line && is_row && definite_cross.is_some()) {
                cross_max = item_cross;
            }
            items[i].layout = Some(child_box);
        }
        sized.push((main_sizes, cross_max));
    }

    // Free cross space goes to the lines or between them (sections 9.4 and 9.6).
    let (mut lines_start, mut lines_gap) = (0, 0);
    if is_row && !single_line {
        let count = sized.len() as i32;
        let used = sized.iter().map(|line| line.1).sum::<i32>() + cross_gap * (count - 1);
        let free = definite_cross.unwrap_or(0).max(least_cross) - used;
        if free > 0 {
            match align_content {
                AlignContent::Stretch => {
                    for (index, line) in sized.iter_mut().enumerate() {
                        line.1 += free / count + i32::from((index as i32) < free % count);
                    }
                }
                AlignContent::FlexStart => {}
                AlignContent::FlexEnd => lines_start = free,
                AlignContent::Center => lines_start = free / 2,
                AlignContent::SpaceBetween => lines_gap = free / (count - 1).max(1),
                AlignContent::SpaceAround => {
                    lines_gap = free / count;
                    lines_start = lines_gap / 2;
                }
                AlignContent::SpaceEvenly => {
                    lines_gap = free / (count + 1);
                    lines_start = lines_gap;
                }
            }
        }
    }
    cross_cursor += lines_start;

    for (line, (main_sizes, cross_max)) in lines.iter_mut().zip(sized) {
        let count = line.end - line.start;
        if count == 0 {
            continue;
        }
        let total_gaps = gap * (count as i32 - 1).max(0);
        let main_size = line_main_size(line);

        let line_baseline = if is_row {
            let mut max_baseline = 0;
            for i in line.start..line.end {
                let item_node = items[i].node_id;
                let item_style = items[i].style(styles);
                if !matches!(
                    resolve_align(align, item_style, is_row),
                    AlignItems::Baseline
                ) {
                    continue;
                }
                if let Some(child_box) = items[i].layout.as_ref() {
                    let baseline = child_box.margin.top
                        + flex_item_baseline(item_style, child_box, true);
                    if baseline > max_baseline {
                        max_baseline = baseline;
                    }
                }
            }
            max_baseline
        } else {
            0
        };

        // Position items along main axis.
        let used_main = main_sizes.iter().copied().fold(total_gaps, i32::saturating_add);
        // If main_size is 0 (content-sized container), use the actual content size.
        let effective_main = if main_size > 0 { main_size } else { used_main };
        let remaining = effective_main - used_main;
        let main_auto_margin_count: i32 = (line.start..line.end)
            .map(|i| {
                let st = items[i].style(styles);
                if is_row {
                    st.margin_left_auto as i32 + st.margin_right_auto as i32
                } else {
                    st.margin_top_auto as i32 + st.margin_bottom_auto as i32
                }
            })
            .sum();
        let main_auto_margin = if remaining > 0 && main_auto_margin_count > 0 {
            remaining / main_auto_margin_count
        } else {
            0
        };

        let mut running_main = 0i32;

        for (idx, i) in (line.start..line.end).enumerate() {
            let item_node = items[i].node_id;
            let item_style = items[i].style(styles);
            let item_align = resolve_align(align, item_style, is_row);
            let no_explicit_h = !item_style.height_by_content && item_style.height.is_none();
            let no_explicit_w = super::has_auto_width(item_style);
            let item_main = main_sizes[idx];

            let is_generated = items[i].generated.is_some();
            let child_box = items[i].layout.as_mut().unwrap();
            let auto_before = if is_row {
                if item_style.margin_left_auto {
                    main_auto_margin
                } else {
                    0
                }
            } else if item_style.margin_top_auto {
                main_auto_margin
            } else {
                0
            };
            let auto_after = if is_row {
                if item_style.margin_right_auto {
                    main_auto_margin
                } else {
                    0
                }
            } else if item_style.margin_bottom_auto {
                main_auto_margin
            } else {
                0
            };
            let lead_offset = if main_auto_margin_count > 0 {
                0
            } else {
                justify_offset_before_item(justify, idx, count, remaining)
            };

            if is_row {
                if is_reverse {
                    let x_pos = effective_main
                        - lead_offset
                        - running_main
                        - auto_before
                        - item_main
                        - auto_after;
                    child_box.x = bw + parent.padding.left + x_pos + child_box.margin.left;
                } else {
                    child_box.x = bw
                        + parent.padding.left
                        + lead_offset
                        + running_main
                        + auto_before
                        + child_box.margin.left;
                }

                let item_h = child_box.height + child_box.margin.top + child_box.margin.bottom;
                let free = (cross_max - item_h).max(0);
                match (item_style.margin_top_auto, item_style.margin_bottom_auto) {
                    (true, true) => {
                        child_box.margin.top = free / 2;
                        child_box.margin.bottom = free - free / 2;
                    }
                    (true, false) => child_box.margin.top = free,
                    (false, true) => child_box.margin.bottom = free,
                    (false, false) => {}
                }
                let cross_offset = match item_align {
                    AlignItems::FlexStart => 0,
                    AlignItems::FlexEnd => cross_max - item_h,
                    AlignItems::Center => (cross_max - item_h).div_euclid(2),
                    AlignItems::Stretch => {
                        if no_explicit_h {
                            let stretched_h =
                                cross_max - child_box.margin.top - child_box.margin.bottom;
                            if item_style.writing_mode.is_vertical() && !is_generated {
                                let relaid = build_block_with_forced_outer_height(
                                    dom,
                                    styles,
                                    pseudo,
                                    item_node,
                                    stretched_h.max(child_box.width),
                                    images,
                                    viewport_w,
                                    definite_container_height.unwrap_or(0),
                                    stretched_h,
                                );
                                *child_box = relaid;
                            } else if !is_generated
                                && (stretched_h > child_box.height && fills_height(dom, styles, pseudo, item_node)
                                    || moves_children(dom, styles, pseudo, item_node))
                            {
                                // Its children line up within the final height.
                                let (x, width, margin) = (child_box.x, child_box.width, child_box.margin);
                                *child_box = super::block::build_block_internal(
                                    dom, styles, pseudo, item_node, width, images, viewport_w,
                                    definite_container_height.unwrap_or(0), 0, None,
                                    Some(width), Some(stretched_h), None, None,
                                );
                                (child_box.x, child_box.margin) = (x, margin);
                            }
                            child_box.height = stretched_h;
                            if !is_generated {
                                super::block::center_stretched_button(dom, item_node, item_style, child_box);
                            }
                        }
                        0
                    }
                    AlignItems::Baseline => {
                        let baseline = child_box.margin.top
                            + flex_item_baseline(item_style, child_box, true);
                        (line_baseline - baseline).max(0)
                    }
                };
                child_box.y = cross_cursor + cross_offset + child_box.margin.top;
            } else {
                if is_reverse {
                    let y_pos = effective_main
                        - lead_offset
                        - running_main
                        - auto_before
                        - item_main
                        - auto_after;
                    child_box.y = cross_cursor + y_pos + child_box.margin.top;
                } else {
                    child_box.y = cross_cursor
                        + lead_offset
                        + running_main
                        + auto_before
                        + child_box.margin.top;
                }

                let item_w = child_box.width + child_box.margin.left + child_box.margin.right;
                // §8.1: auto margins on cross axis take priority over align-self.
                let st = item_style;
                let has_auto_margin_lr = st.margin_left_auto || st.margin_right_auto;
                let cross_offset = if has_auto_margin_lr {
                    let remaining = (available_width - item_w).max(0);
                    if st.margin_left_auto && st.margin_right_auto {
                        child_box.margin.left = remaining / 2;
                        child_box.margin.right = remaining - child_box.margin.left;
                        0
                    } else if st.margin_left_auto {
                        child_box.margin.left = remaining;
                        0
                    } else {
                        child_box.margin.right = remaining;
                        0
                    }
                } else {
                    match item_align {
                        AlignItems::FlexStart => 0,
                        AlignItems::FlexEnd => available_width - item_w,
                        AlignItems::Center => (available_width - item_w).div_euclid(2),
                        AlignItems::Stretch => {
                            if no_explicit_w {
                                child_box.width = clamp_outer_width(
                                    st, available_width - child_box.margin.left - child_box.margin.right,
                                    super::inline_edges(st), available_width,
                                );
                            }
                            0
                        }
                        AlignItems::Baseline => 0,
                    }
                }; // close match + else
                child_box.x = bw + parent.padding.left + cross_offset + child_box.margin.left;
            }

            running_main = running_main
                .saturating_add(auto_before)
                .saturating_add(item_main)
                .saturating_add(auto_after)
                .saturating_add(gap);
        }

        // Move items into parent.
        for i in line.start..line.end {
            if let Some(child_box) = items[i].layout.take() {
                let text = matches!(dom.get(items[i].node_id).node_type, NodeType::Text(_));
                if let Some(style) = items[i].generated.or_else(|| (!text).then(|| &styles[items[i].node_id])) {
                    placed.push((parent.children.len(), style));
                }
                parent.children.push(child_box);
            }
        }

        line.cross_size = cross_max;
        // A gap separates adjacent lines. It never follows the last line,
        // even in nested single-line containers.
        cross_cursor += cross_max;
        if line.end < items.len() {
            cross_cursor += cross_gap + lines_gap;
        }
        // For flex-col: track max height (used_main) across all flex columns.
        if !is_row {
            max_col_main = max_col_main.max(used_main);
        }
    }

    let result = if is_row {
        cross_cursor
    } else {
        parent
            .children
            .iter()
            .map(|child| child.y + child.height + child.margin.bottom)
            .max()
            .unwrap_or(parent.border_top_width + parent.padding.top)
    };
    // Offsets and transforms start from the final place and size, and leave
    // everything else where it is.
    for (index, style) in placed {
        super::block::finish_position(
            &mut parent.children[index], style, available_width, definite_container_height.unwrap_or(0),
        );
    }
    result
}

#[cfg(all(test, feature = "host"))]
#[test]
fn shrink_to_fit_includes_margins_and_gaps_of_empty_flex_items() {
    let mut page = crate::WebView::new_headless(900, 200);
    page.set_html_no_js(r#"<style>body{margin:0}
      #outer{position:absolute;right:0;display:flex} #row{display:flex;gap:8px}
      #spacer{display:flex;margin:0 16px}
      #icon{width:20px;height:20px}
    </style><div id=outer><div id=row><a id=spacer></a> <a id=icon></a></div></div>"#);
    let dom = page.dom().unwrap();
    let width = |id| {
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        page.node_bounds(n).unwrap().2
    };
    assert_eq!(width("row"), 60);
    assert_eq!(width("icon"), 20);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn automatic_margins_across_the_line_center_and_never_stretch() {
    let mut page = crate::WebView::new_headless(900, 700);
    page.set_html_no_js(r#"<style>body{margin:0} .r,.c{display:flex;width:200px;height:300px}
      .c{flex-direction:column} i{display:block;width:50px;height:100px}
    </style><div class=r><p id=a style="margin:auto"><i></i></div>
    <div class=r><p id=b style="margin:auto 0 0"><i></i></p><p id=c style="margin:0 0 auto;align-self:flex-end"><i></i></div>
    <div class=c><p id=d style="margin:0 auto"><i></i></p><p id=e style="margin:0 0 0 auto;max-width:180px"><i></i></div>
    <div class=r style="height:auto"><p id=f style="margin:auto 0"><i></i></p><i style="height:160px"></i></div>
    <div class=r style="height:60px"><p id=g style="margin:auto 0"><i></i></div>"#);
    let dom = page.dom().unwrap();
    let place = |id| page.node_bounds((0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap()).unwrap();
    for (id, expected) in [
        ("a", (75, 100, 50, 100)),
        ("b", (0, 500, 50, 100)),
        ("c", (50, 300, 50, 100)),
        ("d", (75, 600, 50, 100)),
        ("e", (150, 700, 50, 100)),
        ("f", (0, 930, 50, 100)),
        // Too high for its line: the top stays reachable.
        ("g", (0, 1060, 50, 100)),
    ] {
        assert_eq!(place(id), expected, "{id}");
    }
}
