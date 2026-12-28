//! Boxes outside of the flow: absolute, fixed and in the top layer.

use super::*;

/// Promote each visible modal and its own backdrop in opening order. Removing
/// the box from its old parent also escapes ancestor clips and stacking contexts.
pub(super) fn promote_dialogs(root: &mut LayoutBox, dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, w: i32, h: i32) {
    /// The box, and where its parent lies.
    fn take_box(parent: &mut LayoutBox, id: NodeId, at: (i32, i32)) -> Option<(LayoutBox, (i32, i32))> {
        if let Some(i) = parent.children.iter().position(|b| b.node_id == Some(id)) {
            return Some((parent.children.remove(i), at));
        }
        parent.children.iter_mut().find_map(|child| {
            let at = (at.0 + child.x, at.1 + child.y);
            take_box(child, id, at)
        })
    }
    for &id in &dom.modal_dialogs {
        let Some((mut dialog, parent)) = take_box(root, id, (0, 0)) else { continue };
        let style = &styles[id];
        if dom.attr(id, crate::dom::POPOVER).is_some() {
            // Sheets of the browser place it like any other box.
            if !matches!(style.position, Position::Fixed) {
                // Its containing block is the initial one (CSS Positioned
                // Layout 4, 3.2), whatever positioned boxes are around it.
                dialog.x = match (style.left_offset, style.right_offset) {
                    (Some(left), _) => left + style.margin_left - root.x,
                    (None, Some(right)) => w - right - style.margin_right - dialog.width - root.x,
                    _ => dialog.x + parent.0,
                };
                dialog.y = match (style.top, style.bottom_offset) {
                    (Some(top), _) => top + style.margin_top - root.y,
                    (None, Some(bottom)) => h - bottom - style.margin_bottom - dialog.height - root.y,
                    _ => dialog.y + parent.1,
                };
            }
            dialog.is_fixed = matches!(style.position, Position::Fixed);
            root.children.push(on_top(dialog));
            continue;
        }
        if style.left_offset.is_none() && style.right_offset.is_none()
            && style.mixed.left_calc.is_none() && style.mixed.right_calc.is_none() {
            dialog.x = ((w - dialog.width) / 2).max(0);
        }
        if style.top.is_none() && style.bottom_offset.is_none()
            && style.mixed.top_calc.is_none() && style.mixed.bottom_calc.is_none() {
            dialog.y = ((h - dialog.height) / 2).max(0);
        }
        let mut backdrop = match pseudo.part(id) {
            Some(style) => block::look(Some(id), style),
            None => {
                let mut plain = LayoutBox::new(Some(id), BoxType::Block);
                plain.bg_color = crate::style::parts::BACKDROP;
                plain
            }
        };
        backdrop.width = w;
        backdrop.height = h;
        set_rare!(backdrop, effects, is_backdrop, true);
        let hidden = pseudo.part(id).is_some_and(|style| style.display == Display::None);
        for mut layer in (!hidden).then_some(backdrop).into_iter().chain([dialog]) {
            layer.is_fixed = true;
            root.children.push(on_top(layer));
        }
    }
}

/// Above everything else in the document.
pub(super) fn on_top(mut layer: LayoutBox) -> LayoutBox {
    layer.is_positioned = true;
    layer.is_out_of_flow = true;
    layer.creates_stacking_context = true;
    layer.z_index_auto = false;
    layer.z_index = i32::MAX;
    layer.sibling_order = u32::MAX;
    layer
}

pub(super) fn self_alignment_offset(align: AlignItems, available: i32, size: i32) -> i32 {
    match align {
        AlignItems::Center => (available - size) / 2,
        AlignItems::FlexEnd => available - size,
        _ => 0,
    }
}

/// How a flex or grid container places a child that is out of flow and has no
/// insets, as if it were the only item: across and down.
/// https://www.w3.org/TR/css-flexbox-1/#abspos-items
pub(super) fn static_alignment(parent: &ComputedStyle, child: &ComputedStyle) -> Option<(AlignItems, AlignItems)> {
    use crate::style::{FlexDirection, FlexWrap, JustifyContent};
    let flip = |align, reversed: bool| match align {
        AlignItems::Center => AlignItems::Center,
        AlignItems::FlexEnd if reversed => AlignItems::FlexStart,
        AlignItems::FlexEnd => AlignItems::FlexEnd,
        _ if reversed => AlignItems::FlexEnd,
        _ => AlignItems::FlexStart,
    };
    let cross = child.align_self.filter(|_| !child.align_self_is_normal).unwrap_or(parent.align_items);
    let rtl = parent.direction == Direction::Rtl;
    match parent.display {
        Display::Flex | Display::InlineFlex => {
            let main = match parent.justify_content {
                JustifyContent::Center | JustifyContent::SpaceAround | JustifyContent::SpaceEvenly => AlignItems::Center,
                JustifyContent::FlexEnd => AlignItems::FlexEnd,
                _ => AlignItems::FlexStart,
            };
            let swapped = parent.flex_wrap == FlexWrap::WrapReverse;
            Some(match parent.flex_direction {
                FlexDirection::Row => (flip(main, rtl), flip(cross, swapped)),
                FlexDirection::RowReverse => (flip(main, !rtl), flip(cross, swapped)),
                FlexDirection::Column => (flip(cross, swapped != rtl), main),
                FlexDirection::ColumnReverse => (flip(cross, swapped != rtl), flip(main, true)),
            })
        }
        Display::Grid | Display::InlineGrid => {
            let inline = child.justify_self.filter(|_| !child.justify_self_is_normal).unwrap_or(parent.justify_items);
            Some((flip(inline, rtl), flip(cross, false)))
        }
        _ => None,
    }
}

pub(super) fn resolve_inline_alignment(
    keyword: Option<InlineAxisAlignment>,
    fallback_keyword: Option<InlineAxisAlignment>,
    explicit: Option<AlignItems>,
    fallback: AlignItems,
    direction: Direction,
) -> AlignItems {
    match keyword.or(fallback_keyword) {
        Some(InlineAxisAlignment::Start) | Some(InlineAxisAlignment::FirstBaseline) => {
            match direction {
                Direction::Ltr => AlignItems::FlexStart,
                Direction::Rtl => AlignItems::FlexEnd,
            }
        }
        Some(InlineAxisAlignment::End) | Some(InlineAxisAlignment::LastBaseline) => match direction
        {
            Direction::Ltr => AlignItems::FlexEnd,
            Direction::Rtl => AlignItems::FlexStart,
        },
        Some(InlineAxisAlignment::Left) => AlignItems::FlexStart,
        Some(InlineAxisAlignment::Right) => AlignItems::FlexEnd,
        Some(InlineAxisAlignment::Center) => AlignItems::Center,
        Some(InlineAxisAlignment::Stretch) => AlignItems::Stretch,
        None => explicit.unwrap_or(fallback),
    }
}

pub(super) fn resolve_absolute_alignment(
    dom: &Dom,
    root: &mut LayoutBox,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    images: &ImageCache,
    [x, y, width, height]: [i32; 4],
    viewport_w: i32,
    viewport_h: i32,
) {
    // The recursive pass replaces the outermost containing block with the
    // padding box of each positioned ancestor.
    resolve_absolute_alignment_rec(
        dom, root, styles, pseudo, images, root.x, root.y, x, y, width, height, viewport_w,
        viewport_h,
    );
}

/// Re-evaluate the size against the final containing block. CSS percentages
/// and calc() are measured in content or border units according to box-sizing,
/// but the alignment pass and margins always work with the border rectangle.
pub(super) fn constrained_outer_size(
    style: &ComputedStyle,
    horizontal: bool,
    containing: i32,
    edges: i32,
    measured: i32,
) -> i32 {
    let (pct, calc, min, min_calc, max, max_calc) = if horizontal {
        (
            style.width_pct,
            style.mixed.width_calc,
            style.min_width,
            style.mixed.min_width_calc,
            style.max_width,
            style.mixed.max_width_calc,
        )
    } else {
        (
            style.height_pct,
            style.mixed.height_calc,
            style.min_height,
            style.mixed.min_height_calc,
            style.max_height,
            style.mixed.max_height_calc,
        )
    };
    let outer = |px: i32| {
        if style.box_sizing == BoxSizing::BorderBox {
            px.max(edges)
        } else {
            px.max(0).saturating_add(edges)
        }
    };
    let percentage = |p: i32| percent_of(containing, p);
    let limit = |v: i32| {
        if v < 0 {
            percentage(v.saturating_neg())
        } else {
            v
        }
    };
    let calc_px = |(px, p): (i32, i32)| (px / 100).saturating_add(percentage(p));
    let mut size = if containing > 0 {
        calc.map(calc_px)
            .or_else(|| pct.map(percentage))
            .map(outer)
            .unwrap_or(measured)
    } else {
        measured
    };
    if let Some(maximum) = max_calc.map(calc_px).or_else(|| max.map(limit)) {
        size = size.min(outer(maximum));
    }
    size.max(outer(min_calc.map(calc_px).unwrap_or_else(|| limit(min))))
}

/// Generated boxes of inline elements hang on the anchor.
pub(super) fn holds_generated_boxes(bx: &LayoutBox) -> bool {
    bx.inline_role != InlineRole::Part
}

/// Generate out-of-flow content once, after normal layout. This also handles
/// block containers with no inline run and the body, which has no build_block().
pub(super) fn insert_positioned_pseudo<'a>(
    bx: &mut LayoutBox,
    style: Option<&'a ComputedStyle>,
    before: bool,
    images: &ImageCache,
    cb_width: i32,
    viewport_w: i32,
) -> Option<&'a ComputedStyle> {
    let style = style.filter(|s| block::is_positioned_pseudo(s))?;
    let fixed = style.position == Position::Fixed;
    let width = if fixed { viewport_w } else { cb_width };
    let mut generated = block::build_pseudo_element_box(style, width, images, viewport_w)?;
    generated.is_positioned = true;
    generated.is_out_of_flow = true;
    generated.is_fixed = fixed;
    generated.creates_stacking_context |= fixed;
    let follows = !before && bx.inline_role == InlineRole::Anchor;
    generated.static_position_x = Some(if follows {
        bx.static_position_x.unwrap_or(bx.width) - bx.border_right_width - bx.padding.right
    } else {
        bx.border_left_width + bx.padding.left
    });
    generated.static_position_y = Some(if follows {
        bx.static_position_y.unwrap_or(0) + bx.border_top_width + bx.padding.top
    } else if before {
        bx.border_top_width + bx.padding.top
    } else {
        bx.height - bx.border_bottom_width - bx.padding.bottom
    });
    let index = if before { 0 } else { bx.children.len() };
    bx.children.insert(index, generated);
    Some(style)
}

/// Place the out-of-flow boxes below `bx`. Tells whether one of them is fixed
/// to the viewport, so that its place depends on that of `bx`.
pub(super) fn resolve_absolute_alignment_rec(
    dom: &Dom,
    bx: &mut LayoutBox,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    images: &ImageCache,
    abs_x: i32,
    abs_y: i32,
    cb_abs_x: i32,
    cb_abs_y: i32,
    cb_w: i32,
    cb_h: i32,
    viewport_w: i32,
    viewport_h: i32,
) -> bool {
    if bx.children.settled && !bx.subtree_needs_alignment {
        return false;
    }
    // All absolute boxes below a positioned one stay within its reach.
    let contains = bx.node_id.filter(|&id| styles[id].holds_absolute());
    if let Some(children) = contains.and_then(|id| pseudo.reuse.placed(id, bx, [viewport_w, viewport_h])) {
        bx.children = children;
        return false;
    }
    // Lists of this pass alone will not be met again.
    let unplaced = contains.filter(|_| bx.children.is_empty() || bx.children.is_shared())
        .map(|id| (id, bx.children.clone()));
    let mut any_fixed = false;
    let mut next_cb_abs_x = cb_abs_x;
    let mut next_cb_abs_y = cb_abs_y;
    let mut next_cb_w = cb_w;
    let mut next_cb_h = cb_h;

    if let Some(node_id) = bx.node_id {
        if styles[node_id].holds_absolute() {
            next_cb_abs_x = abs_x + bx.border_left_width;
            next_cb_abs_y = abs_y + bx.border_top_width;
            next_cb_w = (bx.width - bx.border_left_width - bx.border_right_width).max(0);
            next_cb_h = (bx.height - bx.border_top_width - bx.border_bottom_width).max(0);
        }
    }

    let parent_content_abs_x = abs_x + bx.border_left_width + bx.padding.left;
    let parent_content_abs_y = abs_y + bx.border_top_width + bx.padding.top;
    let parent_border_abs_x = abs_x;
    let parent_border_w = bx.width;
    // Flex and grid containers may have grown since they placed the child.
    let container = bx.node_id.map(|id| &styles[id])
        .filter(|style| matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid));
    let content_size = (
        (bx.width - bx.border_left_width - bx.border_right_width - bx.padding.left - bx.padding.right).max(0),
        (bx.height - bx.border_top_width - bx.border_bottom_width - bx.padding.top - bx.padding.bottom).max(0),
    );
    let mut before = None;
    let mut after = None;
    if let Some(id) = bx.node_id.filter(|_| holds_generated_boxes(bx)) {
        before = insert_positioned_pseudo(
            bx,
            pseudo.before.get(id).and_then(|s| s.as_deref()),
            true,
            images,
            next_cb_w,
            viewport_w,
        );
        after = insert_positioned_pseudo(
            bx,
            pseudo.after.get(id).and_then(|s| s.as_deref()),
            false,
            images,
            next_cb_w,
            viewport_w,
        );
    }
    let child_count = bx.children.len();
    let in_anchor = bx.inline_role == InlineRole::Anchor;
    for (index, child) in bx.children.iter_mut().enumerate() {
        let mut child_abs_x = if child.is_fixed {
            child.x
        } else {
            abs_x + child.x
        };
        let mut child_abs_y = if child.is_fixed {
            child.y
        } else {
            abs_y + child.y
        };
        let static_start_abs_x = child
            .static_position_x
            .map(|x| abs_x + x)
            .unwrap_or(parent_border_abs_x);
        let static_start_abs_y = child
            .static_position_y
            .map(|y| abs_y + y)
            .unwrap_or(parent_content_abs_y);
        let static_size_x = child.static_position_width.unwrap_or(parent_border_w);
        let static_size_y = child
            .static_position_height
            .unwrap_or(bx.border_top_width + bx.border_bottom_width);

        if child.is_out_of_flow {
            // Generated boxes do not own a DOM node and occupy the two
            // outside positions in the child list.
            let generated = if index == 0 && before.is_some() {
                before
            } else if index + 1 == child_count {
                after
            } else {
                None
            };
            if let Some(style) = child.node_id.map(|id| &styles[id]).or(generated) {
                if style.position == Position::Absolute || style.position == Position::Fixed {
                    let is_fixed = style.position == Position::Fixed;
                    any_fixed |= is_fixed;
                    let justify = if style.justify_self_is_normal {
                        AlignItems::FlexStart
                    } else {
                        resolve_inline_alignment(
                            style.justify_self_inline,
                            None,
                            style.justify_self,
                            AlignItems::Stretch,
                            style.direction,
                        )
                    };
                    let align = if style.align_self_is_normal {
                        AlignItems::FlexStart
                    } else {
                        style.align_self.unwrap_or(AlignItems::Stretch)
                    };

                    let item = container.and_then(|parent| static_alignment(parent, style));
                    // The grid area is the padding box if the grid contains the child.
                    let whole = !is_fixed && container.is_some_and(|parent| parent.holds_absolute()
                        && matches!(parent.display, Display::Grid | Display::InlineGrid));
                    let (static_start_abs_x, static_start_abs_y, static_size_x, static_size_y) = if whole {
                        (next_cb_abs_x, next_cb_abs_y, next_cb_w, next_cb_h)
                    } else if item.is_some() {
                        (parent_content_abs_x, parent_content_abs_y, content_size.0, content_size.1)
                    } else {
                        (static_start_abs_x, static_start_abs_y, static_size_x, static_size_y)
                    };

                    let resolve_axis = |start_auto: bool,
                                        end_auto: bool,
                                        start: i32,
                                        end: i32,
                                        size: &mut i32,
                                        margin_start: &mut i32,
                                        margin_end: &mut i32,
                                        auto_margin_start: bool,
                                        auto_margin_end: bool,
                                        normal_start_align: AlignItems,
                                        item_align: Option<AlignItems>,
                                        cb_start_abs: i32,
                                        cb_size: i32,
                                        static_start_abs: i32,
                                        static_size: i32,
                                        allow_stretch: bool,
                                        horizontal: bool,
                                        edges: i32|
                     -> i32 {
                        if auto_margin_start {
                            *margin_start = 0;
                        }
                        if auto_margin_end {
                            *margin_end = 0;
                        }
                        let available = (cb_size - start - end).max(0);
                        if !start_auto
                            && !end_auto
                            && allow_stretch
                            && normal_start_align == AlignItems::Stretch
                        {
                            *size = (available - *margin_start - *margin_end).max(0);
                        }
                        *size = constrained_outer_size(style, horizontal, cb_size, edges, *size);
                        if !start_auto && !end_auto {
                            let remaining =
                                (available - *size - *margin_start - *margin_end).max(0);
                            if auto_margin_start && auto_margin_end {
                                *margin_start = remaining / 2;
                                *margin_end = remaining - *margin_start;
                            } else if auto_margin_start {
                                *margin_start = remaining;
                            } else if auto_margin_end {
                                *margin_end = remaining;
                            }
                            cb_start_abs + start + *margin_start
                        } else if !start_auto {
                            cb_start_abs + start + *margin_start
                        } else if !end_auto {
                            cb_start_abs + cb_size - end - *size - *margin_end
                        } else {
                            let available = static_size.max(0);
                            static_start_abs + *margin_start
                                + self_alignment_offset(
                                    item_align.unwrap_or(normal_start_align),
                                    available,
                                    *size + *margin_start + *margin_end,
                                )
                        }
                    };

                    let horizontal_cb_size = if is_fixed { viewport_w } else { next_cb_w };
                    let vertical_cb_size = if is_fixed { viewport_h } else { next_cb_h };
                    let left =
                        resolve_inset(style.left_offset, style.mixed.left_calc, horizontal_cb_size, true);
                    let right = resolve_inset(
                        style.right_offset,
                        style.mixed.right_calc,
                        horizontal_cb_size,
                        true,
                    );
                    // This is the post-layout pass. Even an empty positioned
                    // wrapper has a known used height. A percentage of zero
                    // resolves to zero, which is not the same as auto.
                    let top = resolve_inset(
                        style.top,
                        style.mixed.top_calc,
                        vertical_cb_size,
                        true,
                    );
                    let bottom = resolve_inset(
                        style.bottom_offset,
                        style.mixed.bottom_calc,
                        vertical_cb_size,
                        true,
                    );

                    // A static wrapper can be empty in normal flow. Its width
                    // must not clamp an absolutely positioned flex group. Once
                    // the real containing block is known, lay out the items
                    // again if shrink-to-fit changed, before resolving right.
                    if let Some(id) = child.node_id.filter(|_| {
                        !is_fixed && has_auto_width(style) && !(left.is_some() && right.is_some())
                            && horizontal_cb_size != parent_border_w
                    }) {
                        let available = horizontal_cb_size
                            .saturating_sub(left.or(right).unwrap_or(0)).max(0);
                        let preferred = fitting_width(
                            dom, styles, pseudo, id, available, horizontal_cb_size, images, viewport_w,
                        );
                        if preferred.is_some_and(|width| width != child.width) {
                            let mut group = block::build_block_internal(
                                dom, styles, pseudo, id, horizontal_cb_size, images, viewport_w,
                                vertical_cb_size, 0, None, preferred, None, None, None,
                            );
                            group.is_out_of_flow = true;
                            group.is_positioned = true;
                            group.static_position_x = child.static_position_x;
                            group.static_position_y = child.static_position_y;
                            group.static_position_width = child.static_position_width;
                            group.static_position_height = child.static_position_height;
                            *child = group;
                        }
                    }

                    // Insets never stretch replaced elements (CSS 2, 10.3.8).
                    let replaced = child.node_id.filter(|&id| child.image_src.is_some()
                        && matches!(dom.tag(id), Some(Tag::Img | Tag::Svg | Tag::Video | Tag::Canvas | Tag::Iframe)));
                    if let Some(id) = replaced {
                        let start = if left.is_none() && right.is_none() {
                            (static_start_abs_x - if is_fixed { 0 } else { next_cb_abs_x }).max(0)
                        } else {
                            left.unwrap_or(0) + right.unwrap_or(0)
                        };
                        let edges = (
                            child.padding.left + child.padding.right + child.border_left_width + child.border_right_width,
                            child.padding.top + child.padding.bottom + child.border_top_width + child.border_bottom_width,
                        );
                        let natural = natural_size(dom, id, images, style.generated.content_url.as_deref(), style);
                        let space = if natural.fills && has_auto_width(style) { start } else { 0 };
                        let around = replaced::Surroundings {
                            width: Some(horizontal_cb_size - space), height: vertical_cb_size, edges,
                        };
                        let (w, h) = replaced::used_size(style, natural, around);
                        (child.width, child.height) = (w + edges.0, h + edges.1);
                    }

                    let mut width = child.width;
                    let mut ml = child.margin.left;
                    let mut mr = child.margin.right;
                    let desired_abs_x = resolve_axis(
                        left.is_none(),
                        right.is_none(),
                        left.unwrap_or(0),
                        right.unwrap_or(0),
                        &mut width,
                        &mut ml,
                        &mut mr,
                        style.margin_left_auto,
                        style.margin_right_auto,
                        justify,
                        item.map(|item| item.0),
                        if is_fixed { 0 } else { next_cb_abs_x },
                        horizontal_cb_size,
                        static_start_abs_x,
                        static_size_x,
                        has_auto_width(style) && replaced.is_none(),
                        true,
                        child.padding.left
                            + child.padding.right
                            + child.border_left_width
                            + child.border_right_width,
                    );
                    // The children were laid out for the width known then.
                    if width != child.width && !child.children.is_empty() {
                        if let Some(id) = child.node_id {
                            let relaid = block::build_block_internal(
                                dom, styles, pseudo, id, horizontal_cb_size, images, viewport_w,
                                vertical_cb_size, 0, None, Some(width), None, None, None,
                            );
                            child.height = relaid.height;
                            child.children = relaid.children;
                        }
                    }
                    child.width = width;
                    child.margin.left = ml;
                    child.margin.right = mr;

                    let mut height = child.height;
                    let mut mt = child.margin.top;
                    let mut mb = child.margin.bottom;
                    let desired_abs_y = resolve_axis(
                        top.is_none(),
                        bottom.is_none(),
                        top.unwrap_or(0),
                        bottom.unwrap_or(0),
                        &mut height,
                        &mut mt,
                        &mut mb,
                        style.margin_top_auto,
                        style.margin_bottom_auto,
                        align,
                        item.map(|item| item.1),
                        if is_fixed { 0 } else { next_cb_abs_y },
                        vertical_cb_size,
                        static_start_abs_y,
                        static_size_y,
                        style.height.is_none()
                            && style.height_pct.is_none()
                            && style.mixed.height_calc.is_none()
                            && !style.height_by_content
                            && replaced.is_none(),
                        false,
                        child.padding.top
                            + child.padding.bottom
                            + child.border_top_width
                            + child.border_bottom_width,
                    );
                    // A flex item can acquire its cross size after laying out
                    // its out-of-flow children. Once opposing insets have a
                    // definite basis, give descendants the final content size.
                    // The same holds for a percentage or a minimum of it.
                    let percentage = style.height_pct.is_some() || style.mixed.height_calc.is_some();
                    if height != child.height && !child.children.is_empty()
                        && (percentage || top.is_some() && bottom.is_some() && style.height.is_none())
                    {
                        if let Some(id) = child.node_id {
                            let relaid = block::build_block_internal(
                                dom, styles, pseudo, id, horizontal_cb_size, images, viewport_w,
                                vertical_cb_size, 0, None, Some(width), Some(height), None, None,
                            );
                            child.children = relaid.children;
                        }
                    }
                    child.height = height;
                    if child.node_id.is_none() {
                        block::place_generated_text(child, style);
                    }
                    child.margin.top = mt;
                    child.margin.bottom = mb;

                    // Replaced content was initially measured against the
                    // in-flow parent. Its paint area must follow the final
                    // positioned content box, just like its hit rectangle.
                    if child.image_src.is_some() && child.node_id.is_some_and(|id| {
                        matches!(dom.tag(id), Some(Tag::Video | Tag::Iframe | Tag::Canvas | Tag::Img | Tag::Svg))
                    }) {
                        let dx = child.padding.left + child.padding.right
                            + child.border_left_width + child.border_right_width;
                        let dy = child.padding.top + child.padding.bottom
                            + child.border_top_width + child.border_bottom_width;
                        child.image_width = Some(width.saturating_sub(dx).max(0));
                        child.image_height = Some(height.saturating_sub(dy).max(0));
                    }

                    child.x = if is_fixed {
                        desired_abs_x
                    } else {
                        desired_abs_x - abs_x
                    };
                    child.y = if is_fixed {
                        desired_abs_y
                    } else {
                        desired_abs_y - abs_y
                    };
                    apply_transform_translation(child, style);
                    child_abs_x = if is_fixed { child.x } else { abs_x + child.x };
                    child_abs_y = if is_fixed { child.y } else { abs_y + child.y };
                }
            }
        }

        any_fixed |= resolve_absolute_alignment_rec(
            dom,
            child,
            styles,
            pseudo,
            images,
            child_abs_x,
            child_abs_y,
            next_cb_abs_x,
            next_cb_abs_y,
            next_cb_w,
            next_cb_h,
            viewport_w,
            viewport_h,
        );
    }
    if let Some((id, from)) = unplaced.filter(|_| !any_fixed && !bx.children.is_empty()) {
        compute_subtree_bottom(bx, None);
        pseudo.reuse.keep_placed(id, from, bx, [viewport_w, viewport_h]);
    }
    any_fixed
}

/// Compute subtree extents for every node in the tree.
///
/// `subtree_top` / `subtree_bottom` are the minimum/maximum Y extents
/// (relative to parent, same space as `y`) of the node and all its
/// descendants. The tile rasterizer uses this to skip entire subtrees that
/// are fully above or below the visible band.
///
/// Subtrees whose children are settled keep their values. With `pseudo` this
/// also finds out where out-of-flow boxes have to be placed.
pub(crate) fn compute_subtree_bottom(bx: &mut LayoutBox, pseudo: Option<&PseudoStyles>) {
    // In renderer space:
    //   absolute subtree top    = abs_y + subtree_top
    //   absolute subtree bottom = abs_y + subtree_bottom
    let mut min_t = 0;
    let mut max_b = bx.height;
    let mut widest = bx.width;
    let mut has_viewport_positioned = bx.is_fixed || bx.is_sticky;
    let mut has_positioned = has_viewport_positioned || bx.is_positioned || bx.is_out_of_flow;
    let mut has_rotation = bx.effects.is_transformed();
    // Generated wrappers such as lines paint nothing themselves.
    let mut hidden = bx.visibility_hidden || (bx.node_id.is_none() && bx.text.is_none()
        && bx.image_src.is_none() && bx.bg_color == 0 && bx.border_width == 0
        && !bx.children.is_empty() && matches!(bx.box_type, BoxType::LineBox | BoxType::Anonymous));
    if !bx.children.settled {
        for child in &mut bx.children {
            compute_subtree_bottom(child, pseudo);
        }
    }
    let mut needs_alignment = holds_generated_boxes(bx) && pseudo.zip(bx.node_id).is_some_and(|(pseudo, id)| {
        [&pseudo.before, &pseudo.after].iter().any(|styles| {
            styles.get(id).and_then(Option::as_deref).is_some_and(block::is_positioned_pseudo)
        })
    });
    for child in &bx.children {
        needs_alignment |= child.is_out_of_flow || child.subtree_needs_alignment;
        let ct = child.y + child.subtree_top;
        let cb = child.y + child.subtree_bottom;
        widest = widest.max(child.subtree_width);
        if ct < min_t {
            min_t = ct;
        }
        if cb > max_b {
            max_b = cb;
        }
        has_viewport_positioned |= child.subtree_has_viewport_positioned;
        has_positioned |= child.subtree_has_positioned;
        has_rotation |= child.subtree_has_rotation;
        hidden &= child.subtree_hidden;
    }
    bx.subtree_top = min_t;
    bx.subtree_bottom = max_b;
    bx.subtree_width = widest;
    bx.subtree_has_viewport_positioned = has_viewport_positioned;
    bx.subtree_has_positioned = has_positioned;
    bx.subtree_has_rotation = has_rotation;
    // A scale of zero leaves nothing of the descendants either.
    bx.subtree_hidden = hidden || bx.effects.transform_sx == 0 || bx.effects.transform_sy == 0;
    bx.subtree_needs_alignment = needs_alignment;
    bx.children.settled = true;
}
