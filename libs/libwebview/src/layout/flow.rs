//! Children of a block, one below the other.

use super::*;

/// Layout a list of child node IDs within the given available width.
/// Appends resulting `LayoutBox`es to `parent.children` and returns the total
/// height consumed.
///
/// `viewport_w` is the full viewport width; required for correct `position:fixed`
/// sizing and placement (independent of the current containing block width).
pub(crate) fn layout_children(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    available_width: i32,
    parent: &mut LayoutBox,
    _parent_node: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    viewport_h: i32,
    parent_height: i32,
    abs_y: i32,
    layout_budget_bottom: Option<i32>,
) -> i32 {
    layout_children_ex_with_budget(
        dom,
        styles,
        pseudo,
        child_ids,
        available_width,
        parent,
        _parent_node,
        images,
        viewport_w,
        viewport_h,
        parent_height,
        None,
        None,
        abs_y,
        layout_budget_bottom,
    )
}

/// `<center>` and the `align` attribute also move blocks, `text-align` only
/// moves lines, https://html.spec.whatwg.org/#align-descendants
pub(super) fn legacy_alignment(dom: &Dom, node: NodeId, align: TextAlignVal) -> TextAlignVal {
    let mut above = (align != TextAlignVal::Left).then_some(node);
    while let Some(id) = above {
        if dom.tag(id) == Some(Tag::Center) || dom.attr(id, "align").is_some() {
            return align;
        }
        if matches!(dom.tag(id), Some(Tag::Table | Tag::Body)) {
            break;
        }
        above = dom.nodes[id].parent;
    }
    TextAlignVal::Left
}

pub(super) fn establishes_block_formatting_context(style: &ComputedStyle) -> bool {
    style.scrolls()
        || matches!(
            style.display,
            Display::InlineBlock
                | Display::FlowRoot
                | Display::TableCell
                | Display::Flex
                | Display::InlineFlex
                | Display::Grid
                | Display::InlineGrid
        )
        || style.float != FloatVal::None
        || matches!(style.position, Position::Absolute | Position::Fixed)
        || !style.align_content_is_normal
        || columns::is_container(style)
        || style.columns.span_all
}

/// The same for a node in its place. Items of flex and grid containers keep
/// their floats and margins to themselves, whatever their display.
pub(super) fn contains_its_flow(dom: &Dom, styles: &[ComputedStyle], node: NodeId) -> bool {
    let around = core::iter::successors(dom.get(node).parent, |&id| dom.get(id).parent)
        .filter_map(|id| styles.get(id)).find(|style| style.display != Display::Contents);
    establishes_block_formatting_context(&styles[node])
        || dom.tag(node) == Some(Tag::Fieldset)
        || around.is_some_and(|style| matches!(style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid))
}

/// CSS 2.1 §8.3.1 combines the largest positive and most negative
/// contributions. Keep both when a margin continues through a parent.
pub(super) fn adjoining_margins(
    previous: i32,
    previous_negative: i32,
    next: i32,
    next_negative: i32,
) -> (i32, i32) {
    let a = previous_negative.min(previous);
    let b = next_negative.min(next);
    let negative = a.min(b);
    ((previous - a).max(next - b) + negative, negative)
}

/// Whether the top and bottom margins of a block touch each other, as nothing
/// in it separates them (CSS 2, section 8.3.1).
pub(crate) fn margins_meet(made: &LayoutBox, style: &ComputedStyle) -> bool {
    made.height == 0
        && made.padding.top == 0
        && made.padding.bottom == 0
        && style.has_thin_padding() == [false; 2]
        && made.border_top_width == 0
        && made.border_bottom_width == 0
        && style.clear == ClearVal::None
        && made.form_field.is_none()
        && made.image_src.is_none()
        && !establishes_block_formatting_context(style)
        && made.children.iter().all(|c| c.is_out_of_flow || c.height == 0)
}

/// Like `layout_children` but also accepts optional pre-built block pseudo-element boxes
/// (from the parent's `::before` / `::after`) that must be placed INSIDE the flow.
pub(crate) fn layout_children_ex_with_budget(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    available_width: i32,
    parent: &mut LayoutBox,
    _parent_node: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    viewport_h: i32,
    parent_height: i32,
    before_block: Option<LayoutBox>,
    after_block: Option<LayoutBox>,
    abs_y: i32,
    layout_budget_bottom: Option<i32>,
) -> i32 {
    // Children start after the border and padding on the top-left.
    let bw = parent.border_left_width;
    let top_border = parent.border_top_width;
    let parent_horizontal_border = parent.border_left_width + parent.border_right_width;
    let flow_width = if parent.width > 0 {
        (parent.width - parent.padding.left - parent.padding.right - parent_horizontal_border)
            .max(0)
    } else {
        available_width.max(0)
    };
    let mut cursor_y: i32 = top_border + parent.padding.top;
    let mut prev_margin_bottom: i32 = 0;
    // The most negative of the margins that were combined into it.
    let mut prev_negative: i32 = 0;
    let mut float_ctx = FloatContext::new(flow_width);
    let parent_is_bfc = contains_its_flow(dom, styles, _parent_node);
    // Floats from around this block, measured from its own content edge.
    let inset = parent.margin.left + bw + parent.padding.left;
    float_ctx.floats = pseudo.around.of(_parent_node);
    for float in &mut float_ctx.floats {
        float.x -= inset;
    }
    let from_around = float_ctx.floats.len();
    let mut can_collapse_top = !parent_is_bfc
        && top_border == 0
        && parent.padding.top == 0
        && !styles.get(_parent_node).is_some_and(|style| style.has_thin_padding()[0])
        && parent.children.is_empty()
        && before_block.is_none()
        && parent.node_id == Some(_parent_node);

    // The top margin quirk concerns the first box in normal flow.
    // An empty block already counts even when margins collapse through it.
    let mut body_start = dom.quirks() && dom.tag(_parent_node) == Some(Tag::Body)
        && parent.node_id == Some(_parent_node) && parent.children.is_empty() && before_block.is_none();

    // Generated blocks move below floats even if they are empty and have no
    // box here.
    let before_clear = pseudo.before.get(_parent_node)
        .and_then(|ps| ps.as_deref())
        .filter(|ps| block::is_block_pseudo(ps) && !block::is_positioned_pseudo(ps))
        .map_or(ClearVal::None, |ps| ps.clear);
    if before_clear != ClearVal::None {
        cursor_y = cursor_y.max(float_ctx.clear_y(before_clear));
    }

    // Place ::before block pseudo-element at the start of the flow.
    if let Some(mut b) = before_block {
        let mt = b.margin.top;
        let mb = b.margin.bottom;
        b.x += bw + parent.padding.left + b.margin.left;
        b.y += cursor_y + mt;
        cursor_y += b.height + mt + mb;
        prev_margin_bottom = mb;
        prev_negative = 0;
        parent.children.push(b);
    }

    // Collect absolutely/fixed-positioned children to lay out after normal flow.
    let mut deferred_abs: Vec<(NodeId, i32, i32, i32, i32)> = Vec::new();

    // Advance monotonically over all list items, including hidden ones.
    // Other entry points (isolated relayout, grid) use the sibling scan.
    let mut list_cursor = 0;
    let mut numbers = None;
    // Inline generated content stands on the first and the last line. Where
    // these are not next to inline children it gets a line of its own.
    let container = &styles[_parent_node];
    let own_flow = parent.node_id == Some(_parent_node) || container.display == Display::Contents;
    let generated = |made: &Vec<Option<alloc::sync::Arc<ComputedStyle>>>| made.get(_parent_node)
        .and_then(|made| made.as_deref())
        .filter(|ps| !block::is_block_pseudo(ps) || block::is_inline_decoration(ps)).cloned();
    let (mut before_inline, mut after_inline) = (generated(&pseudo.before), generated(&pseudo.after));
    let mut marker = if parent.node_id == Some(_parent_node) { markers::inline_box(parent) } else { None };
    let generated_line = |marker: Option<LayoutBox>, before: Option<&ComputedStyle>, after: Option<&ComputedStyle>, parent: &mut LayoutBox,
                          float_ctx: &mut FloatContext, cursor_y: &mut i32| {
        if !own_flow || marker.is_none() && before.is_none() && after.is_none() {
            return false;
        }
        let mut space = LineSpace { floats: float_ctx, top: *cursor_y, placed: Vec::new() };
        let lines = layout_inline_content_with_pseudo(
            dom, styles, pseudo, &[], flow_width, bw + parent.padding.left, images, container.text_align,
            container.line_height, viewport_w, parent_height, marker, before, after, Some(&mut space), Some(container),
        );
        let any = !lines.is_empty();
        for mut line in lines {
            *cursor_y += line.y;
            line.y = *cursor_y;
            *cursor_y += line.height;
            parent.children.push(line);
        }
        parent.children.append(&mut space.placed);
        any
    };
    let in_flow_block = |id: NodeId| {
        let style = &styles[id];
        style.display == Display::Contents && !is_svg(dom, id)
            || !matches!(style.position, Position::Absolute | Position::Fixed)
                && style.float == FloatVal::None && is_block_level(dom, id, style)
    };
    let mut i = 0;
    while i < child_ids.len() {
        if layout_budget_bottom
            .map(|budget_bottom| abs_y + cursor_y >= budget_bottom && !parent.children.is_empty())
            .unwrap_or(false)
        {
            pseudo.reuse.cut();
            break;
        }

        let cid = child_ids[i];
        let style = &styles[cid];

        if style.display == Display::None {
            i += 1;
            continue;
        }

        if (before_inline.is_some() || marker.is_some()) && in_flow_block(cid)
            && generated_line(marker.take(), before_inline.take().as_ref(), None, parent, &mut float_ctx, &mut cursor_y)
        {
            can_collapse_top = false;
            body_start = false;
            prev_margin_bottom = 0;
            prev_negative = 0;
        }

        // Only elements with generated content are left here, see `flat`.
        if style.display == Display::Contents && !is_svg(dom, cid) {
            let mut inner = LayoutBox::new(None, BoxType::Block);
            inner.width = flow_width;
            inner.x = bw + parent.padding.left;
            inner.y = cursor_y;
            let generated = |made: &Vec<Option<_>>| made.get(cid).and_then(|made: &Option<alloc::sync::Arc<ComputedStyle>>| {
                let made = made.as_deref().filter(|made| block::is_block_pseudo(made) && !block::is_inline_decoration(made))?;
                block::build_pseudo_element_box(made, flow_width, images, viewport_w)
            });
            inner.height = layout_children_ex_with_budget(
                dom, styles, pseudo, pseudo.children(dom, cid), flow_width, &mut inner, cid, images,
                viewport_w, parent_height, 0,
                generated(&pseudo.before), generated(&pseudo.after), abs_y + cursor_y, layout_budget_bottom,
            );
            cursor_y += inner.height;
            can_collapse_top &= inner.height == 0;
            body_start &= inner.children.is_empty();
            parent.children.push(inner);
            i += 1;
            continue;
        }

        // Skip absolute/fixed from normal flow — position them after.
        if matches!(style.position, Position::Absolute | Position::Fixed) {
            let li = float_ctx.left_intrusion_at(cursor_y, 1);
            let ri = float_ctx.right_intrusion_at(cursor_y, 1);
            let static_width = (flow_width - li - ri).max(0);
            // Static position starts at the margin edge. Out-of-flow margins
            // do not collapse with siblings, and resolve_axis adds the
            // element's own margin when both vertical insets are auto.
            let static_y = cursor_y;
            let static_x = bw + parent.padding.left + li;
            deferred_abs.push((cid, static_x, static_y, static_width, 0));
            i += 1;
            continue;
        }

        let suppress_top = body_start && style.ua_margin_top && style.float == FloatVal::None;
        let top_margin = if suppress_top { 0 } else { style.margin_top };

        // Handle `clear` property — advance cursor past cleared floats.
        // A float with it only moves itself, not what comes after it.
        let floats = style.float != FloatVal::None && is_block_level(dom, cid, style);
        if style.clear != ClearVal::None && !floats {
            let clear_to = float_ctx.clear_y(style.clear);
            let margin = if is_block_level(dom, cid, style) { top_margin } else { 0 };
            // The border edge meets the float, unless the margin alone
            // already moves it past that (CSS 2, section 9.5.2).
            let edge = if can_collapse_top {
                cursor_y
            } else {
                cursor_y + adjoining_margins(prev_margin_bottom, prev_negative, margin, 0).0 - prev_margin_bottom
            };
            if clear_to > edge {
                cursor_y = clear_to - margin;
                prev_margin_bottom = 0;
                prev_negative = 0;
                can_collapse_top = false;
            }
        }

        let is_block = is_block_level(dom, cid, style);
        if is_block {
            // ── Floated elements ──
            if style.float != FloatVal::None {
                let placed = build_fitting(dom, styles, pseudo, cid, flow_width, images, viewport_w, parent_height);
                parent.children.push(float_ctx.place(placed, style, cursor_y, bw + parent.padding.left));
                i += 1;
                continue;
            }

            // ── Normal block flow ──
            body_start = false;
            let parent_style = &styles[_parent_node];
            let child_style = &styles[cid];
            // A plain block keeps its width next to floats, only its lines
            // get shorter. Others stand beside the floats or, if they are too
            // wide, below them (CSS 2, section 9.5).
            let beside = !float_ctx.floats.is_empty() && shares_floats(dom, cid, child_style);
            let mut edge = if can_collapse_top {
                cursor_y
            } else {
                cursor_y + adjoining_margins(prev_margin_bottom, prev_negative, top_margin, 0).0 - prev_margin_bottom
            };
            if !beside && !float_ctx.floats.is_empty() {
                let edges = if child_style.box_sizing == BoxSizing::BorderBox { 0 } else { inline_edges(child_style) };
                let least = child_style.width.unwrap_or(0).max(child_style.min_width).max(0);
                if least > 0 {
                    let wide = least + edges + child_style.margin_left + child_style.margin_right;
                    let y = float_ctx.find_y_for_float(FloatVal::None, wide, 1, edge);
                    if y > edge {
                        edge = y;
                        cursor_y = y - top_margin;
                        prev_margin_bottom = 0;
                        prev_negative = 0;
                        can_collapse_top = false;
                    }
                }
            }
            let (li, ri) = if beside {
                (0, 0)
            } else {
                (float_ctx.left_intrusion_at(edge, 1), float_ctx.right_intrusion_at(edge, 1))
            };
            let effective_avail = (flow_width - li - ri).max(0);
            let parent_justify = if parent_style.justify_items_specified {
                resolve_inline_alignment(
                    parent_style.justify_items_inline,
                    None,
                    Some(parent_style.justify_items),
                    AlignItems::Stretch,
                    child_style.direction,
                )
            } else {
                AlignItems::FlexStart
            };
            let justify = if child_style.justify_self_is_normal {
                AlignItems::FlexStart
            } else {
                resolve_inline_alignment(
                    child_style.justify_self_inline,
                    parent_style.justify_items_inline,
                    child_style.justify_self,
                    parent_justify,
                    child_style.direction,
                )
            };
            let has_explicit_self_alignment = parent_style.justify_items_specified
                || child_style.justify_self_is_normal
                || child_style.justify_self.is_some()
                || child_style.justify_self_inline.is_some();
            let is_widget_like = matches!(
                dom.tag(cid),
                Some(Tag::Input | Tag::Select | Tag::Textarea | Tag::Button)
            );
            let use_fit_content_width = justify != AlignItems::Stretch
                && child_style.width.is_none()
                && child_style.width_pct.is_none()
                && child_style.mixed.width_calc.is_none()
                && !child_style.width_max_content
                && !child_style.width_min_content
                && !child_style.width_fit_content
                && (has_explicit_self_alignment || is_widget_like);
            let fitting = if use_fit_content_width {
                fitting_width(dom, styles, pseudo, cid, effective_avail, effective_avail, images, viewport_w)
            } else {
                None
            };

            let child_box = if table::is_internal(child_style) {
                // Rows and cells outside of a table form one of their own.
                let from = i;
                while i + 1 < child_ids.len() && {
                    let next = child_ids[i + 1];
                    table::is_internal(&styles[next]) || match &dom.get(next).node_type {
                        NodeType::Text(text) => text.trim().is_empty(),
                        NodeType::Comment(_) => true,
                        _ => false,
                    }
                } {
                    i += 1;
                }
                let space = table::Space {
                    available_width: effective_avail, parent_height, forced_width: None, forced_height: None,
                };
                table::layout_anonymous_table(
                    dom, styles, pseudo, _parent_node, &child_ids[from..=i], space, images, viewport_w,
                )
            } else {
                let (collapsed, _) = adjoining_margins(prev_margin_bottom, prev_negative, top_margin, 0);
                let child_y = cursor_y + collapsed - prev_margin_bottom;
                let ordinal = if dom.tag(cid) == Some(Tag::Li)
                    && core::ptr::eq(child_ids, pseudo.children(dom, _parent_node))
                {
                    let numbers = numbers.get_or_insert_with(|| markers::Numbers::new(dom, _parent_node));
                    for &skipped in &child_ids[list_cursor..i] {
                        numbers.take(dom, skipped);
                    }
                    list_cursor = i + 1;
                    numbers.take(dom, cid)
                } else {
                    None
                };
                let build = |y: i32| {
                    if beside {
                        pseudo.around.send(float_ctx.floats.iter().filter(|float| float.y + float.height > y)
                            .map(|float| PlacedFloat { y: float.y - y, ..float.clone() }).collect());
                    }
                    block::build_block_internal(
                        dom,
                        styles,
                        pseudo,
                        cid,
                        effective_avail,
                        images,
                        viewport_w,
                        parent_height,
                        abs_y + child_y,
                        layout_budget_bottom,
                        fitting,
                        None,
                        Some(block::FlowPosition { ordinal, suppress_top }),
                        None,
                    )
                };
                let guess = if can_collapse_top { cursor_y } else { child_y };
                let made = build(guess);
                // The margins of its first children can move it further.
                let y = if can_collapse_top {
                    cursor_y
                } else {
                    cursor_y + adjoining_margins(prev_margin_bottom, prev_negative, made.margin.top, made.collapsed_top_negative).0
                        - prev_margin_bottom
                };
                if beside && y != guess { build(y) } else { made }
            };

            // Collapse before placement, using margins rather than the
            // visual y coordinate. Relative positioning and transforms
            // must not change the position of following siblings.
            let mut passes = None;
            let placed_y = if can_collapse_top {
                (parent.margin.top, parent.collapsed_top_negative) = adjoining_margins(
                    parent.margin.top,
                    parent.collapsed_top_negative,
                    child_box.margin.top,
                    child_box.collapsed_top_negative,
                );
                // Empty wrappers (including those containing only fixed
                // descendants) leave the first margin adjoining the parent.
                can_collapse_top = margins_meet(&child_box, child_style);
                if can_collapse_top {
                    (parent.margin.top, parent.collapsed_top_negative) = adjoining_margins(
                        parent.margin.top, parent.collapsed_top_negative, child_box.margin.bottom, 0,
                    );
                    passes = Some((cursor_y, 0, 0));
                }
                cursor_y
            } else {
                let (collapsed, negative) = adjoining_margins(
                    prev_margin_bottom,
                    prev_negative,
                    child_box.margin.top,
                    child_box.collapsed_top_negative,
                );
                if margins_meet(&child_box, child_style) {
                    let (all, negative) = adjoining_margins(collapsed, negative, child_box.margin.bottom, 0);
                    passes = Some((cursor_y + all - prev_margin_bottom, all, negative));
                }
                cursor_y + collapsed - prev_margin_bottom
            };

            let mut placed = child_box;
            let relative_x = placed.x;
            let relative_y = placed.y;
            let stretch_self = justify == AlignItems::Stretch
                && has_explicit_self_alignment
                && child_style.width.is_none()
                && child_style.width_pct.is_none()
                && child_style.mixed.width_calc.is_none()
                && !child_style.width_max_content
                && !child_style.width_min_content
                && !child_style.width_fit_content;

            if stretch_self {
                placed.width = (effective_avail - placed.margin.left - placed.margin.right).max(0);
            }

            let total_child_w = placed.width + placed.margin.left + placed.margin.right;
            let justify_offset = match justify {
                AlignItems::Center => (effective_avail - total_child_w).max(0) / 2,
                AlignItems::FlexEnd => (effective_avail - total_child_w).max(0),
                _ => 0,
            };
            placed.x =
                bw + parent.padding.left + li + placed.margin.left + justify_offset + relative_x;

            let parent_align = legacy_alignment(dom, _parent_node, parent_style.text_align);
            if justify == AlignItems::Stretch || justify == AlignItems::FlexStart {
                if parent_align == TextAlignVal::Center {
                    if total_child_w < effective_avail {
                        placed.x = bw
                            + parent.padding.left
                            + li
                            + (effective_avail - total_child_w) / 2
                            + relative_x;
                    }
                } else if parent_align == TextAlignVal::Right {
                    if total_child_w < effective_avail {
                        placed.x = bw + parent.padding.left + li + effective_avail - total_child_w
                            + relative_x;
                    }
                }
            }

            placed.y = placed_y + relative_y;
            // Ordinary block descendants share this float context. Translate
            // their exclusion rectangles, not just the lowest edge: later
            // siblings may fit alongside a float, need to drop, or clear it.
            if !placed.escaping_floats.is_empty() {
                let x = placed.x - relative_x - bw - parent.padding.left
                    + placed.border_left_width + placed.padding.left;
                for mut f in core::mem::take(&mut placed.escaping_floats).into_vec() {
                    f.x = f.x.saturating_add(x);
                    f.y = f.y.saturating_add(placed_y);
                    float_ctx.add(f);
                }
            }
            // The margin behind an empty block is one with that before it.
            (cursor_y, prev_margin_bottom, prev_negative) = passes
                .unwrap_or((placed_y + placed.height + placed.margin.bottom, placed.margin.bottom, 0));

            parent.children.push(placed);
            if layout_budget_bottom
                .map(|budget_bottom| abs_y + cursor_y >= budget_bottom)
                .unwrap_or(false)
            {
                pseudo.reuse.cut();
                break;
            }
            i += 1;
        } else {
            // ── Inline run ──
            // Collect consecutive non-block-level siblings.  Absolutely- or
            // fixed-positioned elements that happen to sit inside an inline
            // run are out-of-flow per CSS 2.1 §9.3 and must not be laid out
            // by the inline path (which would assign them a 0×0 box and
            // ignore their `top/right/bottom/left/width/height`).  Defer
            // them to the same per-block abs loop that handles block-level
            // OOF children — that path resolves the proper containing block
            // (padding box of the nearest positioned ancestor).
            let run_start = i;
            let mut filtered = Vec::new();
            let mut chunk_start = run_start;
            let oof_static_x = bw + parent.padding.left;
            let oof_static_w = flow_width.max(0);
            let mut last_inline = None;
            let mut inline_anchors = Vec::new();
            while i < child_ids.len() {
                let sid = child_ids[i];
                let ss = &styles[sid];
                if ss.display == Display::None
                    || matches!(ss.position, Position::Absolute | Position::Fixed)
                {
                    filtered.extend_from_slice(&child_ids[chunk_start..i]);
                    chunk_start = i + 1;
                }
                if ss.display == Display::None {
                    i += 1;
                    continue;
                }
                if matches!(ss.position, Position::Absolute | Position::Fixed) {
                    if matches!(ss.display, Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
                        && ss.left_offset.is_none() && ss.mixed.left_calc.is_none()
                        && ss.right_offset.is_none() && ss.mixed.right_calc.is_none()
                    {
                        if let Some(previous) = last_inline {
                            inline_anchors.push((deferred_abs.len(), previous));
                        }
                    }
                    deferred_abs.push((sid, oof_static_x, cursor_y, oof_static_w, 0));
                    i += 1;
                    continue;
                }
                // The lines find the place of a float among them.
                if ss.float != FloatVal::None && last_inline.is_some() {
                    i += 1;
                    continue;
                }
                if is_block_level(dom, sid, ss) {
                    break;
                }
                if matches!(&dom.get(sid).node_type, crate::dom::NodeType::Element { .. })
                    || matches!(&dom.get(sid).node_type, crate::dom::NodeType::Text(t) if !t.trim().is_empty())
                {
                    last_inline = Some(sid);
                }
                i += 1;
            }
            let inline_ids = if filtered.is_empty() {
                &child_ids[chunk_start..i]
            } else {
                filtered.extend_from_slice(&child_ids[chunk_start..i]);
                &filtered[..]
            };

            // CSS §9.2.1: Whitespace-only text nodes between block-level siblings do NOT
            // generate boxes and must not advance the block cursor.
            // Check: if every node in this inline run is either display:none or a
            // whitespace-only text node, and there are no pseudo-element contributions,
            // skip the run entirely.
            let blank = |id: NodeId| match &dom.get(id).node_type {
                NodeType::Text(text) => text.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')),
                NodeType::Comment(_) => true,
                NodeType::Element { .. } => false,
            };
            let is_last_run = child_ids[i..].iter().all(|&id| styles[id].display == Display::None || blank(id)
                || matches!(styles[id].position, Position::Absolute | Position::Fixed) || styles[id].float != FloatVal::None);
            {
                let has_no_pseudo = marker.is_none() && before_inline.is_none() && (after_inline.is_none() || !is_last_run);
                let all_whitespace = inline_ids.iter().all(|&nid| {
                    if styles[nid].display == Display::None {
                        return true;
                    }
                    blank(nid)
                });
                if all_whitespace && has_no_pseudo {
                    continue;
                }
            }

            // Query float intrusions for inline content.
            let mut space = LineSpace { floats: &mut float_ctx, top: cursor_y, placed: Vec::new() };

            let parent_style = &styles[_parent_node];
            let parent_align = parent_style.text_align;

            let before_inline_ps = before_inline.take();
            let after_inline_ps = if is_last_run { after_inline.take() } else { None };

            let mut line_boxes = layout_inline_content_with_pseudo(
                dom,
                styles,
                pseudo,
                inline_ids,
                flow_width,
                bw + parent.padding.left,
                images,
                parent_align,
                parent_style.line_height,
                viewport_w,
                parent_height,
                marker.take(),
                before_inline_ps.as_ref(),
                after_inline_ps.as_ref(),
                Some(&mut space),
                Some(parent_style),
            );
            let placed_floats = space.placed;
            for placed in &mut line_boxes {
                let h = placed.height;
                if flow_width > 0 && placed.width > flow_width {
                    let overflow = placed.width - flow_width;
                    let correction = match parent_align {
                        TextAlignVal::Center => overflow / 2,
                        TextAlignVal::Right => overflow,
                        _ => 0,
                    };
                    if correction != 0 {
                        for child in &mut placed.children {
                            child.x -= correction;
                        }
                    }
                    placed.width = flow_width;
                }
                // Lines without room beside a float leave a gap.
                cursor_y += placed.y;
                placed.y = cursor_y;
                cursor_y += h;
            }
            // The static position of an out-of-flow inline follows its
            // preceding fragment on the actual line, after line wrapping
            // and alignment. The positioned child itself takes no space.
            if !inline_anchors.is_empty() {
                let mut ends = alloc::collections::BTreeMap::new();
                for line in &line_boxes {
                    for child in &line.children {
                        if let Some(id) = child.node_id {
                            ends.insert(id, (line.x + child.x + child.width + child.margin.right, line.y));
                        }
                    }
                }
                for (index, previous) in inline_anchors {
                    if let Some(&(x, y)) = ends.get(&previous) {
                        deferred_abs[index].1 = x;
                        deferred_abs[index].2 = y;
                    }
                }
            }
            let empty_lines = line_boxes.iter().all(inline::is_blank_line);
            body_start &= empty_lines;
            let blank = empty_lines && placed_floats.is_empty();
            can_collapse_top &= line_boxes.is_empty() || blank;
            if parent.children.is_empty() {
                parent.children = line_boxes.into();
            } else {
                parent.children.extend(line_boxes);
            }
            parent.children.extend(placed_floats);
            if !blank {
                prev_margin_bottom = 0;
                prev_negative = 0;
            }
            if layout_budget_bottom
                .map(|budget_bottom| abs_y + cursor_y >= budget_bottom)
                .unwrap_or(false)
            {
                pseudo.reuse.cut();
                break;
            }
        }
    }

    if i >= child_ids.len()
        && generated_line(marker.take(), before_inline.as_ref(), after_inline.as_ref(), parent, &mut float_ctx, &mut cursor_y)
    {
        prev_margin_bottom = 0;
        prev_negative = 0;
    }

    // Position absolutely/fixed elements out of flow.
    for &(abs_id, static_x, static_y, static_w, static_h) in &deferred_abs {
        let abs_style = &styles[abs_id];
        let is_fixed_pos = abs_style.position == Position::Fixed;
        let uses_initial_abs_cb = !is_fixed_pos
            && (parent.node_id == Some(dom.find_body().unwrap_or(0)) || dom.tag(_parent_node) == Some(Tag::Html))
            && !styles[_parent_node].holds_absolute();

        // Containing block size for the absolute element.
        // CSS 2.1 §10.1: the containing block for an absolutely-positioned
        // element is the *padding box* of the nearest positioned ancestor, not
        // its content box.  Percentage widths/heights and inset offsets on the
        // abs element resolve against that padding box.
        //
        // For the height, `parent_height` here is the parent's *definite*
        // content-box height (or 0 when not definite); we extend it with any
        // content already laid out in flow, so containers whose height comes
        // from in-flow content (e.g. the classic Next.js `padding-bottom: %`
        // aspect-ratio trick) still expose a non-zero containing block.
        let parent_pad_box_w = (parent.width - parent_horizontal_border).max(0);
        let pad_top = parent.padding.top;
        let pad_bot = parent.padding.bottom;
        let in_flow_content_h = (cursor_y - top_border - pad_top).max(0);
        let parent_content_h = parent_height.max(in_flow_content_h);
        let parent_pad_box_h = parent_content_h + pad_top + pad_bot;
        let cb_width = if is_fixed_pos || uses_initial_abs_cb {
            viewport_w
        } else {
            parent_pad_box_w
        };
        let cb_height = if is_fixed_pos || uses_initial_abs_cb {
            viewport_h
        } else {
            parent_pad_box_h
        };

        // CSS §10.3.7: For absolute elements with width:auto and BOTH left and right
        // specified, width = cb_width - left - right (- margins, treated as 0).
        // This pre-computes the width to pass into build_block.
        let sizing_width = if has_auto_width(abs_style)
            && abs_style.left_offset.is_some()
            && abs_style.right_offset.is_some()
        {
            let l = abs_style.left_offset.unwrap_or(0);
            let r = abs_style.right_offset.unwrap_or(0);
            (cb_width - l - r).max(0)
        } else if has_auto_width(abs_style) {
            measure_abs_auto_width(dom, styles, pseudo, abs_id, images, viewport_w, cb_width)
        } else {
            cb_width
        };

        let mut abs_box = build_block(
                dom,
                styles,
                pseudo,
                abs_id,
                sizing_width,
                images,
                viewport_w,
                cb_height,
            );

        if has_auto_width(abs_style)
            && !(abs_style.left_offset.is_some() && abs_style.right_offset.is_some())
        {
            shrink_abs_box_to_contents(&mut abs_box);
        }

        // Note: height for abs elements with top+bottom is now computed inside
        // build_block (CSS §10.6.4), so children can be laid out correctly.

        if is_fixed_pos {
            // position:fixed — coordinates are viewport-relative.
            // The renderer honours `is_fixed = true` by ignoring accumulated parent offsets.
            let top = resolve_inset(abs_style.top, abs_style.mixed.top_calc, viewport_h, true);
            let left = resolve_inset(abs_style.left_offset, abs_style.mixed.left_calc, viewport_w, true);
            let right = resolve_inset(
                abs_style.right_offset,
                abs_style.mixed.right_calc,
                viewport_w,
                true,
            );
            let bottom = resolve_inset(
                abs_style.bottom_offset,
                abs_style.mixed.bottom_calc,
                viewport_h,
                true,
            );

            abs_box.x = left.unwrap_or(0) + abs_box.margin.left;
            abs_box.y = top.unwrap_or(0) + abs_box.margin.top;

            if left.is_none() {
                if let Some(r) = right {
                    abs_box.x = (viewport_w - r - abs_box.width - abs_box.margin.right).max(0);
                }
            }
            if top.is_none() {
                if let Some(b) = bottom {
                    abs_box.y = (viewport_h - b - abs_box.height - abs_box.margin.bottom).max(0);
                }
            }

            abs_box.is_fixed = true;
            abs_box.is_out_of_flow = true;
            abs_box.is_positioned = true;
        } else {
            // position:absolute — coordinates relative to the direct containing block (parent box).
            let top = resolve_inset(abs_style.top, abs_style.mixed.top_calc, cb_height, cb_height > 0);
            let left = resolve_inset(abs_style.left_offset, abs_style.mixed.left_calc, cb_width, true);
            let right = resolve_inset(abs_style.right_offset, abs_style.mixed.right_calc, cb_width, true);
            let bottom = resolve_inset(
                abs_style.bottom_offset,
                abs_style.mixed.bottom_calc,
                cb_height,
                cb_height > 0,
            );
            let (content_x, content_y) = if uses_initial_abs_cb {
                (0, 0)
            } else {
                // Absolute containing blocks are established by the padding box,
                // so the origin is after the border, not after border+padding.
                (bw, top_border)
            };

            abs_box.x = content_x + left.unwrap_or(0) + abs_box.margin.left;
            abs_box.y = content_y + top.unwrap_or(0) + abs_box.margin.top;

            if left.is_none() {
                if let Some(r) = right {
                    abs_box.x = content_x + cb_width - r - abs_box.width - abs_box.margin.right;
                } else {
                    abs_box.x = static_x;
                }
            }
            if top.is_none() {
                if let Some(b) = bottom {
                    abs_box.y = content_y + cb_height - b - abs_box.height - abs_box.margin.bottom;
                } else {
                    abs_box.y = static_y;
                }
            }
        }

        apply_transform_translation(&mut abs_box, abs_style);
        abs_box.is_out_of_flow = true;
        abs_box.is_positioned = true;
        abs_box.static_position_x = Some(static_x);
        abs_box.static_position_y = Some(static_y);
        abs_box.static_position_width = Some(static_w);
        abs_box.static_position_height = Some(static_h);
        parent.children.push(abs_box);
    }

    // Deferred absolute boxes are appended after layout. Recover DOM
    // order for ties in paint and hit testing without moving flow fragments.
    if !deferred_abs.is_empty() && parent.children.len() > 1 {
        let order: alloc::collections::BTreeMap<_, _> = child_ids.iter().enumerate()
            .map(|(i, &id)| (id, (i + 1) as u32)).collect();
        for child in &mut parent.children {
            child.sibling_order = child.node_id.and_then(|id| order.get(&id).copied()).unwrap_or(0);
        }
    }

    // Clearfix rules often use generated content with `display: table`, and
    // real-world CSS sometimes mutates display through fallbacks. Apply the
    // pseudo clear even if it did not generate a visible block box.
    let after_clear = if _parent_node < pseudo.after.len() {
        pseudo.after[_parent_node]
            .as_ref()
            .filter(|ps| !block::is_positioned_pseudo(ps))
            .map(|ps| ps.clear)
            .unwrap_or(ClearVal::None)
    } else {
        ClearVal::None
    };
    if after_clear != ClearVal::None {
        let clear_to = float_ctx.clear_y(after_clear);
        if clear_to > cursor_y {
            cursor_y = clear_to;
        }
    }

    // Place ::after block pseudo-element at the end of the flow.
    if let Some(mut b) = after_block {
        let mt = b.margin.top;
        let mb = b.margin.bottom;
        b.x += bw + parent.padding.left + b.margin.left;
        b.y += cursor_y + mt;
        cursor_y += b.height + mt + mb;
        parent.children.push(b);
    }

    // BFC (Block Formatting Context) containment (CSS2 §9.4.1, CSS Display §3):
    // Elements that establish a new BFC must contain their own floated children.
    // If any floats extend below cursor_y, expand cursor_y to cover them.
    if parent_is_bfc {
        cursor_y = cursor_y.max(float_ctx.clear_y(ClearVal::Both));
    } else {
        parent.escaping_floats = float_ctx.floats.split_off(from_around).into_boxed_slice();
    }

    cursor_y
}
