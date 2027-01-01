//! Block-level layout: `build_block()` builds a block box for a single DOM node.

use crate::css::deferred::percent_of;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, Tag};
use crate::style::{BorderSide, TablePart, 
    resolve_inset, resolve_margins, AlignContent, BoxSizing, ComputedStyle, Direction, Display, FlexDirection,
    FontStyleVal, FontWeight, ListStylePosition, OverflowVal, Position, PseudoStyles, TextAlignVal, TextDeco,
    Visibility,
};
use crate::ImageCache;

use super::rare::set_rare;
use super::flex::layout_flex;
use super::grid::{layout_grid, GridSpace};
use super::{
    apply_transform_translation, edges_from, font_size_px, is_bold, is_italic,
    layout_children_ex_with_budget, link_href,
    BoxType, FormFieldKind, LayoutBox,
};

// CSS percentage padding on all four sides uses the containing inline size.
pub(super) fn resolve_box_padding(style: &ComputedStyle, padding_pct_basis: i32) -> super::Edges {
    let resolve_padding = |px: i32, pct: Option<i32>| -> i32 {
        pct.map(|v| percent_of(padding_pct_basis, v))
            .unwrap_or(px)
    };
    edges_from(
        resolve_padding(style.padding_top, style.mixed.padding_top_pct),
        resolve_padding(style.padding_right, style.mixed.padding_right_pct),
        resolve_padding(style.padding_bottom, style.mixed.padding_bottom_pct),
        resolve_padding(style.padding_left, style.mixed.padding_left_pct),
    )
}

pub(super) fn resolve_definite_block_calc(calc: (i32, i32), containing_height: i32) -> Option<i32> {
    let (px100, pct100) = calc;
    if pct100 != 0 && containing_height <= 0 {
        return None;
    }
    Some((px100 / 100 + percent_of(containing_height.max(0), pct100)).max(0))
}

/// The style of a replaced element whose container already chose its width.
/// The height follows from it by the ratio.
fn flexed(style: &ComputedStyle, around: super::replaced::Surroundings, outer: Option<i32>) -> alloc::borrow::Cow<'_, ComputedStyle> {
    let Some(outer) = outer else { return alloc::borrow::Cow::Borrowed(style) };
    let mut style = style.clone();
    let edges = if style.box_sizing == BoxSizing::BorderBox { 0 } else { around.edges.0 };
    style.width = Some((outer - edges).max(0));
    (style.width_pct, style.mixed.width_calc) = (None, None);
    (style.width_max_content, style.width_min_content, style.width_fit_content) = (false, false, false);
    (style.min_width, style.mixed.min_width_calc, style.min_width_content) = (0, None, None);
    (style.max_width, style.mixed.max_width_calc, style.max_width_content) = (None, None, None);
    alloc::borrow::Cow::Owned(style)
}

#[cfg(test)]
mod tests {
    use super::resolve_definite_block_calc;

    #[test]
    fn percentage_block_calc_without_definite_height_stays_auto() {
        assert_eq!(resolve_definite_block_calc((-20_000, 10_000), 0), None);
    }

    #[test]
    fn definite_block_calc_clamps_negative_result_to_zero() {
        assert_eq!(resolve_definite_block_calc((-56_000, 10_000), 208), Some(0));
    }

    #[test]
    fn definite_block_calc_resolves_google_logo_spacer_case() {
        assert_eq!(resolve_definite_block_calc((-20_000, 10_000), 208), Some(8));
    }
}

/// Build a block-level layout box for a single DOM node.
///
/// `viewport_w` is the full viewport width, passed down to child layout calls
/// so that `position:fixed` descendants can be positioned correctly.
pub fn build_block(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    // Definite height of the containing block (0 = no definite height / auto).
    // Used to resolve percentage heights. Per CSS spec, if the parent has no
    // definite height, `height: X%` computes to `auto`.
    parent_height: i32,
) -> LayoutBox {
    build_block_with_budget(
        dom,
        styles,
        pseudo,
        node_id,
        available_width,
        images,
        viewport_w,
        parent_height,
        0,
        None,
    )
}

pub fn build_block_with_budget(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    parent_height: i32,
    abs_y: i32,
    layout_budget_bottom: Option<i32>,
) -> LayoutBox {
    build_block_internal(
        dom,
        styles,
        pseudo,
        node_id,
        available_width,
        images,
        viewport_w,
        parent_height,
        abs_y,
        layout_budget_bottom,
        None,
        None,
        None,
        None,
    )
}

pub(super) fn build_block_with_forced_outer_height(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    parent_height: i32,
    forced_outer_height: i32,
) -> LayoutBox {
    build_block_internal(
        dom,
        styles,
        pseudo,
        node_id,
        available_width,
        images,
        viewport_w,
        parent_height,
        0,
        None,
        None,
        Some(forced_outer_height),
        None,
        None,
    )
}

pub(super) fn build_block_with_forced_outer_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    parent_height: i32,
    forced_outer_width: i32,
) -> LayoutBox {
    build_block_internal(
        dom,
        styles,
        pseudo,
        node_id,
        available_width,
        images,
        viewport_w,
        parent_height,
        0,
        None,
        Some(forced_outer_width),
        None,
        None,
        None,
    )
}

/// Information from the preceding siblings in normal block flow.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct FlowPosition {
    pub ordinal: Option<i32>,
    pub suppress_top: bool,
}

pub(super) fn build_block_internal(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    parent_height: i32,
    abs_y: i32,
    layout_budget_bottom: Option<i32>,
    forced_outer_width: Option<i32>,
    forced_outer_height: Option<i32>,
    position: Option<FlowPosition>,
    cell_borders: Option<[BorderSide; 4]>,
) -> LayoutBox {
    let position = position.unwrap_or_default();
    let floats = pseudo.around.arrive();
    let fresh = |budget| {
        pseudo.around.enter(node_id, &floats);
        let made = build_block_fresh(
            dom, styles, pseudo, node_id, available_width, images, viewport_w, parent_height,
            abs_y, budget, forced_outer_width, forced_outer_height, position, cell_borders,
        );
        pseudo.around.leave(&floats);
        made
    };
    if !pseudo.reuse.accepts(node_id) {
        return fresh(layout_budget_bottom);
    }
    let input = super::reuse::Input {
        available_width, viewport_w, parent_height, forced_outer_width, forced_outer_height, position, cell_borders,
        floats: floats.clone(),
    };
    if let Some(known) = pseudo.reuse.find(node_id, &input) {
        #[cfg(feature = "host")]
        super::reuse::verify(node_id, &known, || {
            let mut made = fresh(None);
            super::compute_subtree_bottom(&mut made, Some(pseudo));
            made
        });
        return known;
    }
    let (mut made, complete) = pseudo.reuse.watch(|| fresh(layout_budget_bottom));
    super::compute_subtree_bottom(&mut made, Some(pseudo));
    // The budget leaves out what follows below. Such a box is of no use later.
    if complete {
        pseudo.reuse.store(node_id, input, &made);
    }
    made
}

/// A box with everything about its look that does not depend on its size.
pub(super) fn styled_box(dom: &Dom, node_id: NodeId, style: &ComputedStyle, ordinal: Option<i32>) -> LayoutBox {
    let mut bx = look(Some(node_id), style);
    if matches!(dom.tag(node_id), Some(Tag::Button | Tag::Input | Tag::Select | Tag::Textarea))
        && style.keeps_native_look()
    {
        bx.native_look = true;
        bx.border_radius = 3;
        (bx.border_top_left_radius, bx.border_top_right_radius) = (3, 3);
        (bx.border_bottom_left_radius, bx.border_bottom_right_radius) = (3, 3);
    }
    bx.link_url = link_href(dom, node_id);
    bx.list_marker = super::markers::of(dom, node_id, style, ordinal);
    bx
}

pub(super) fn copy_borders(bx: &mut LayoutBox, style: &ComputedStyle) {
    bx.border_top_width = style.border_top.width;
    bx.border_right_width = style.border_right.width;
    bx.border_bottom_width = style.border_bottom.width;
    bx.border_left_width = style.border_left.width;
    bx.border_top_color = style.border_top.color;
    bx.border_right_color = style.border_right.color;
    bx.border_bottom_color = style.border_bottom.color;
    bx.border_left_color = style.border_left.color;
    bx.border_top_style = style.border_top.style;
    bx.border_right_style = style.border_right.style;
    bx.border_bottom_style = style.border_bottom.style;
    bx.border_left_style = style.border_left.style;
}

/// Whether the box is an item of a flex or grid container. `z-index` counts
/// for those without a position too (Flexbox 5.4, Grid 1 section 10).
fn is_item(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    pseudo.flat.slots.box_parent(dom, styles, node_id).is_some_and(|id| matches!(
        styles[id].display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid))
}

/// The part of `styled_box` that generated boxes share with elements.
pub(super) fn look(node_id: Option<NodeId>, style: &ComputedStyle) -> LayoutBox {
    let mut bx = LayoutBox::new(node_id, BoxType::Block);
    bx.color = style.color;
    bx.background_color_specified = style.background_color_specified;
    set_rare!(bx, form, text_indent, style.text_indent);
    bx.bg_color = if style.background_color_is_current {
        style.color
    } else {
        style.background_color
    };
    bx.accent_color = style.accent_color;
    bx.uses_dark_color_scheme = style.color_scheme == crate::style::ColorSchemeVal::Dark;
    bx.appearance_none = style.appearance == crate::style::AppearanceVal::None;
    bx.border_color = style.border_color;
    bx.border_radius = style.border_radius;
    bx.font_size = style.font_size;
    bx.bold = is_bold(style);
    bx.italic = is_italic(style);
    bx.set_text_line(style.text_line());
    // Resolve web font ID from font-family.
    if let Some(ref family) = style.font_family {
        if let Some(wf_id) = crate::lookup_web_font_variant(family, style.font_cut(), bx.italic) {
            bx.custom_font_id = wf_id;
        }
    }
    bx.text_align = style.text_align;
    bx.list_marker_inside = style.list_style_position == ListStylePosition::Inside;
    // Overflow clipping: `hidden` and `scroll` always clip.
    // `auto` clips too (a scrollbar would hide overflow; since we don't render
    // scrollbars, we clip to prevent content from overlapping other boxes).
    (bx.overflow_hidden, bx.clips_across) = style.cuts_off();
    // A non-invertible scale suppresses painting and hit testing of the
    // entire subtree, but the original dimensions still participate in flow.
    bx.visibility_hidden = matches!(style.visibility, Visibility::Hidden | Visibility::Collapse)
        || style.effects.transform_sx == 0 || style.effects.transform_sy == 0;
    bx.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    bx.opacity = style.opacity;
    set_rare!(bx, effects, backdrop_filter_blur, style.effects.backdrop_filter.blur_px);
    bx.is_positioned = style.position != Position::Static;
    copy_borders(&mut bx, style);
    bx.border_top_left_radius = style.border_top_left_radius;
    bx.border_top_right_radius = style.border_top_right_radius;
    bx.border_bottom_right_radius = style.border_bottom_right_radius;
    bx.border_bottom_left_radius = style.border_bottom_left_radius;
    // Outline
    bx.set_outline(style);
    // Shadows
    bx.box_shadows = style.effects.box_shadows.clone();
    bx.text_shadows = style.text_shadows.clone();
    // Text overflow
    bx.text_overflow_ellipsis =
        matches!(style.text_overflow, crate::style::TextOverflowVal::Ellipsis);
    // Background image
    bx.set_image_layers(style, style);
    // Letter spacing
    bx.letter_spacing = style.letter_spacing;
    // Z-index — only applies to positioned elements (CSS2 §9.9.1).
    // Elements with `position: static` ignore z-index.
    if style.position != Position::Static {
        bx.z_index = style.z_index;
        bx.z_index_auto = style.z_index_auto;
    }
    // Stacking context creation (CSS2 §9.9.1, CSS3 Compositing):
    // - Positioned elements with explicit z-index (not auto) — includes z-index: 0
    // - Elements with opacity < 1
    // - Elements with CSS transform
    bx.creates_stacking_context = (style.position != Position::Static && !style.z_index_auto)
        || style.opacity < 255;
    super::apply_transform_rotation(&mut bx, style);
    // Filter & clip-path
    set_rare!(bx, effects, filter, style.effects.filter.clone());
    set_rare!(bx, effects, clip_path, style.effects.clip_path.clone());
    set_rare!(bx, effects, clip_rect, style.effects.clip_rect);
    set_rare!(bx, effects, border_image, style.effects.border_image.clone());
    bx
}

fn build_block_fresh(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    images: &ImageCache,
    viewport_w: i32,
    parent_height: i32,
    abs_y: i32,
    layout_budget_bottom: Option<i32>,
    forced_outer_width: Option<i32>,
    forced_outer_height: Option<i32>,
    position: FlowPosition,
    cell_borders: Option<[BorderSide; 4]>,
) -> LayoutBox {
    let ordinal = position.ordinal;
    let style = &styles[node_id];
    let tag = dom.tag(node_id);

    if super::table::part(style) == TablePart::Table {
        let space = super::table::Space {
            available_width, parent_height, forced_width: forced_outer_width, forced_height: forced_outer_height,
        };
        return super::table::layout_table(dom, styles, pseudo, node_id, space, images, viewport_w);
    }

    let mut bx = styled_box(dom, node_id, style, ordinal);
    bx.list_marker = super::markers::styled(dom, pseudo, node_id, style, ordinal);
    if let Some(part) = pseudo.part(node_id) {
        set_rare!(bx, effects, part, Some(super::rare::PartLook::new(part)));
    }
    if style.position == Position::Static && !style.z_index_auto && is_item(dom, styles, pseudo, node_id) {
        (bx.z_index, bx.z_index_auto, bx.creates_stacking_context) = (style.z_index, false, true);
    }
    if let Some([top, right, bottom, left]) = cell_borders {
        (bx.border_top_width, bx.border_top_color, bx.border_top_style) = (top.width, top.color, top.style);
        (bx.border_right_width, bx.border_right_color, bx.border_right_style) = (right.width, right.color, right.style);
        (bx.border_bottom_width, bx.border_bottom_color, bx.border_bottom_style) = (bottom.width, bottom.color, bottom.style);
        (bx.border_left_width, bx.border_left_color, bx.border_left_style) = (left.width, left.color, left.style);
    }
    let (margin_top, margin_right, margin_bottom, margin_left) =
        resolve_margins(style, available_width);
    // Discard only this box's own margin, before its descendants collapse
    // with it. An explicit margin on a nested block still contributes.
    let margin_top = if position.suppress_top { 0 } else { margin_top };
    bx.margin = edges_from(margin_top, margin_right, margin_bottom, margin_left);
    let padding_pct_basis = if style.writing_mode.is_vertical() && parent_height > 0 {
        parent_height
    } else {
        available_width
    }
    .max(0);
    bx.padding = resolve_box_padding(style, padding_pct_basis);

    // ---- Width resolution ----
    let horizontal_border = bx.border_left_width + bx.border_right_width;
    let vertical_border = bx.border_top_width + bx.border_bottom_width;
    let is_border_box = matches!(style.box_sizing, BoxSizing::BorderBox);
    let vertical_non_content = bx.padding.top + bx.padding.bottom + vertical_border;
    let definite_h_for_aspect = if let Some(h) = style.height {
        Some(h)
    } else if let Some(pct) = style.height_pct {
        if pct > 0 && parent_height > 0 {
            Some(percent_of(parent_height, pct))
        } else {
            None
        }
    } else if let Some((px100, pct100)) = style.mixed.height_calc {
        resolve_definite_block_calc((px100, pct100), parent_height)
    } else {
        None
    };

    // max-content / min-content / fit-content: measure intrinsic width.
    let intrinsic_w: Option<i32> = if style.width_max_content {
        let content_w = super::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w);
        Some(content_w)
    } else if style.width_min_content {
        // min-content: use the minimum (longest unbreakable word).
        let content_w =
            super::intrinsic_min_width(dom, styles, pseudo, node_id, images, viewport_w);
        Some(content_w)
    } else if style.width_fit_content {
        // fit-content: min(max-content, max(min-content, available)).
        let max_w = super::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w);
        let min_w = super::intrinsic_min_width(dom, styles, pseudo, node_id, images, viewport_w);
        let avail = available_width - bx.margin.left - bx.margin.right;
        Some(max_w.min(avail).max(min_w))
    } else {
        None
    };

    // Resolve explicit width (px, percentage, or calc).
    let explicit_w = if let Some(w) = intrinsic_w {
        Some(w)
    } else if let Some(w) = style.width {
        Some(w)
    } else if let Some(pct) = style.width_pct {
        Some(percent_of(available_width, pct))
    } else if let Some((px100, pct100)) = style.mixed.width_calc {
        // calc(): px component (fixed-100) + pct component (fixed-100) of container width.
        let px_part = px100 / 100;
        let pct_part = percent_of(available_width, pct100);
        Some(px_part + pct_part)
    } else if style.aspect_ratio > 0 {
        definite_h_for_aspect.map(|h| {
            let edges = (
                bx.padding.left + bx.padding.right + horizontal_border,
                bx.padding.top + bx.padding.bottom + vertical_border,
            );
            super::replaced::ratio_outer_width(style, h, edges)
        })
    } else {
        None
    };

    // Controls keep their natural width as blocks. As items of a flex or grid
    // container their alignment decides instead.
    let explicit_w = explicit_w.or_else(|| {
        let item = || is_item(dom, styles, pseudo, node_id);
        let edges = bx.padding.left + bx.padding.right + horizontal_border;
        let outer = if tag == Some(Tag::Button) {
            if matches!(style.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
                || matches!(style.position, Position::Absolute | Position::Fixed) || item()
            {
                return None;
            }
            super::flex::measure_max_content(dom, styles, pseudo, node_id, images, viewport_w)
        } else {
            let content = super::controls::content_width(dom, style, node_id)?;
            if tag != Some(Tag::Textarea) && item() {
                return None;
            }
            content + edges
        };
        let outer = outer.min((available_width - bx.margin.left - bx.margin.right).max(edges));
        Some(if is_border_box { outer } else { outer - edges })
    });

    // Compute outer-box width.
    if let Some(w) = explicit_w {
        // Intrinsic widths are already full outer widths (content + padding + border).
        if intrinsic_w.is_some() {
            bx.width = w.max(0);
        } else if w >= 0 {
            if is_border_box {
                bx.width = w;
            } else {
                bx.width = w + bx.padding.left + bx.padding.right + horizontal_border;
            }
        } else {
            bx.width = available_width - bx.margin.left - bx.margin.right;
        }
    } else {
        bx.width = available_width - bx.margin.left - bx.margin.right;
    }

    // Apply min-width / max-width.
    let resolve_min_max = |val: i32| -> i32 {
        if val < 0 {
            percent_of(available_width, -val)
        } else {
            val
        }
    };
    let resolve_min_max_calc = |calc: (i32, i32)| -> i32 {
        calc.0 / 100 + percent_of(available_width, calc.1)
    };
    if let Some(mw) = style
        .max_width
        .or_else(|| style.mixed.max_width_calc.map(resolve_min_max_calc))
    {
        let max = resolve_min_max(mw);
        let max_outer = if is_border_box {
            max
        } else {
            max + bx.padding.left + bx.padding.right + horizontal_border
        };
        if bx.width > max_outer {
            bx.width = max_outer;
        }
    }
    let min_width_val = if let Some(calc) = style.mixed.min_width_calc {
        resolve_min_max_calc(calc)
    } else {
        style.min_width
    };
    if min_width_val > 0 || min_width_val < 0 {
        let min = resolve_min_max(min_width_val);
        let min_outer = if is_border_box {
            min
        } else {
            min + bx.padding.left + bx.padding.right + horizontal_border
        };
        if bx.width < min_outer {
            bx.width = min_outer;
        }
    }

    let content_limit = |kind| super::content_size(
        dom, styles, pseudo, node_id, images, viewport_w, kind, available_width - bx.margin.left - bx.margin.right,
    );
    if let Some(max) = style.max_width_content.map(content_limit) {
        bx.width = bx.width.min(max);
    }
    if let Some(min) = style.min_width_content.map(content_limit) {
        bx.width = bx.width.max(min);
    }

    if let Some(forced_w) = forced_outer_width {
        bx.width = forced_w.max(0);
    }

    bx.width = bx.width.max(bx.padding.left + bx.padding.right + horizontal_border);

    // Handle margin:auto for in-flow boxes. Absolutely/fixed positioned boxes
    // resolve auto margins later together with inset constraints. Those of
    // floats are zero (CSS 2.1, 10.3.5).
    if !matches!(style.position, Position::Absolute | Position::Fixed) && style.float == crate::style::FloatVal::None {
        let remaining = available_width - bx.width - bx.margin.left - bx.margin.right;
        if style.margin_left_auto && style.margin_right_auto {
            if remaining >= 0 {
                bx.margin.left = remaining / 2;
                bx.margin.right = remaining - bx.margin.left;
            } else if matches!(style.direction, Direction::Rtl) {
                // CSS2.1 §10.3.3: in over-constrained RTL blocks, keep the
                // inline-end auto margin at 0 and push the inline-start side.
                bx.margin.right = 0;
                bx.margin.left = remaining;
            } else {
                // CSS2.1 §10.3.3: in over-constrained LTR blocks, keep the
                // inline-start auto margin at 0 and let the end side go negative.
                bx.margin.left = 0;
                bx.margin.right = remaining;
            }
        } else if style.margin_left_auto {
            if remaining >= 0 {
                bx.margin.left = remaining;
            } else if matches!(style.direction, Direction::Rtl) {
                bx.margin.left = remaining;
                bx.margin.right = 0;
            } else {
                bx.margin.left = 0;
                bx.margin.right += remaining;
            }
        } else if style.margin_right_auto {
            if remaining >= 0 {
                bx.margin.right = remaining;
            } else if matches!(style.direction, Direction::Rtl) {
                bx.margin.right = 0;
                bx.margin.left += remaining;
            } else {
                bx.margin.right = remaining;
            }
        }
    }

    // Handle <hr> specifically.
    // Handle <iframe> as a replaced element.  The browser host can render the
    // subdocument into the image cache under this synthetic key.
    if matches!(tag,Some(Tag::Iframe | Tag::Canvas | Tag::Video)) {
        let around = super::replaced::Surroundings {
            width: Some(available_width),
            height: parent_height,
            edges: (
                bx.padding.left + bx.padding.right + horizontal_border,
                bx.padding.top + bx.padding.bottom + vertical_border,
            ),
        };
        let natural = super::natural_size(dom, node_id, images, None, style);
        let (content_w, content_h) = super::replaced::used_size(&flexed(style, around, forced_outer_width), natural, around);

        bx.image_src = Some(match tag {
            Some(Tag::Canvas) => crate::canvas_snapshot_key(node_id),
            Some(Tag::Video) => super::video_picture(dom, node_id, images),
            _ => crate::iframe_snapshot_key(node_id),
        });
        bx.image_width = Some(content_w);
        bx.image_height = Some(content_h);
        set_rare!(bx, effects, object_fit, style.effects.object_fit);
        bx.height = content_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.width = content_w + bx.padding.left + bx.padding.right + horizontal_border;
        return bx;
    }

    // Handle <img> as block/inline-block replaced element.
    if matches!(tag, Some(Tag::Img | Tag::Svg)) || dom.has_tag_name(node_id, "a-img") || style.generated.content_url.is_some() {
        let around = super::replaced::Surroundings {
            width: Some(available_width),
            height: parent_height,
            edges: (
                bx.padding.left + bx.padding.right + horizontal_border,
                bx.padding.top + bx.padding.bottom + vertical_border,
            ),
        };
        let natural = super::natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
        let (content_w, content_h) = super::replaced::used_size(&flexed(style, around, forced_outer_width), natural, around);

        // The browser keeps drawn icons in the image cache.
        bx.image_src = if tag == Some(Tag::Svg) {
            Some(super::svg_inline_key(node_id))
        } else {
            style.generated.content_url.clone().or_else(|| dom.image_url(node_id))
        };
        bx.image_width = Some(content_w);
        bx.image_height = Some(content_h);
        set_rare!(bx, effects, object_fit, style.effects.object_fit);
        set_rare!(bx, effects, object_position_x, style.effects.object_position_x);
        set_rare!(bx, effects, object_position_x_is_percent, style.effects.object_position_x_is_percent);
        set_rare!(bx, effects, object_position_y, style.effects.object_position_y);
        set_rare!(bx, effects, object_position_y_is_percent, style.effects.object_position_y_is_percent);
        bx.height = content_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.width = content_w + bx.padding.left + bx.padding.right + horizontal_border;
        return bx;
    }

    let control = super::controls::kind(dom, node_id);
    if let Some(kind) = control {
        super::controls::describe(dom, node_id, kind, &mut bx);
        if kind == FormFieldKind::Hidden {
            (bx.width, bx.height) = (0, 0);
            return bx;
        }
    }

    // Inner (content) width for child layout.
    let inner_w = bx.width - bx.padding.left - bx.padding.right - horizontal_border;
    let inner_w = inner_w.max(0);
    let resolve_height_calc =
        |calc: (i32, i32)| -> Option<i32> { resolve_definite_block_calc(calc, parent_height) };
    // Opposing insets determine the margin box *before* child layout.
    // The resulting content height is definite for percentage descendants.
    let stretched_height = if matches!(style.position, Position::Absolute | Position::Fixed)
        && parent_height > 0
        && style.height.is_none()
        && style.height_pct.is_none()
        && style.mixed.height_calc.is_none()
        && !style.height_by_content
    {
        resolve_inset(style.top, style.mixed.top_calc, parent_height, true)
            .zip(resolve_inset(style.bottom_offset, style.mixed.bottom_calc, parent_height, true))
            .map(|(top, bottom)| {
                (parent_height - top - bottom - bx.margin.top - bx.margin.bottom)
                    .max(vertical_non_content)
            })
    } else {
        None
    };
    let forced_outer_height = forced_outer_height.or(stretched_height);
    let explicit_outer_height_hint = if let Some(h) = forced_outer_height {
        Some(h.max(0))
    } else if let Some(h) = style.height {
        Some(if is_border_box {
            h
        } else {
            h + vertical_non_content
        })
    } else if let Some(pct) = style.height_pct {
        if pct > 0 && parent_height > 0 {
            let resolved_h = percent_of(parent_height, pct);
            Some(if is_border_box {
                resolved_h
            } else {
                resolved_h + vertical_non_content
            })
        } else {
            None
        }
    } else if let Some(calc) = style.mixed.height_calc {
        resolve_height_calc(calc).map(|resolved_h| {
            if is_border_box {
                resolved_h
            } else {
                resolved_h + vertical_non_content
            }
        })
    } else if style.aspect_ratio > 0 && inner_w > 0 {
        // CSS Sizing 4 §2.4: when the box has a definite inline size and
        // `aspect-ratio` is set, its block size is computed from the ratio.
        // This makes the height definite for the purpose of resolving
        // percentage heights on descendants (and abs-positioned descendants
        // resolving their containing block height against the padding box).
        let across = bx.padding.left + bx.padding.right + horizontal_border;
        Some(super::replaced::ratio_outer_height(style, inner_w, (across, vertical_non_content)))
    } else {
        None
    };
    let definite_parent_content_h = explicit_outer_height_hint.map(|mut outer_h| {
        if let Some(mh) = style
            .max_height
            .or_else(|| style.mixed.max_height_calc.and_then(resolve_height_calc))
        {
            let max_outer = if is_border_box {
                mh
            } else {
                mh + vertical_non_content
            };
            if outer_h > max_outer {
                outer_h = max_outer;
            }
        }
        let min_height_val = style
            .mixed.min_height_calc
            .and_then(resolve_height_calc)
            .unwrap_or(style.min_height);
        if min_height_val > 0 {
            let min_outer = if is_border_box {
                min_height_val
            } else {
                min_height_val + vertical_non_content
            };
            if outer_h < min_outer {
                outer_h = min_outer;
            }
        }
        (outer_h - vertical_non_content).max(0)
    });
    if bx.height == 0 {
        if let Some(content_h_hint) = definite_parent_content_h {
            bx.height = content_h_hint.max(0);
        }
    }
    // Lay out children — dispatch to flex, grid, or block flow.
    // Inject ::before / ::after block-level pseudo-element boxes.
    // Inline pseudo-elements are injected into the inline run by layout_children / layout_inline_content.
    let mut children = pseudo.children(dom, node_id);

    // The legend of a fieldset stands on its top border, everything else
    // below it.
    let mut below_legend = 0;
    let mut rest = Vec::new();
    let legend = super::rendered_legend(dom, styles, children, node_id).map(|id| {
        rest.extend(children.iter().copied().filter(|&child| child != id));
        children = &rest;
        let mut legend = super::build_fitting(dom, styles, pseudo, id, inner_w, images, viewport_w, 0);
        legend.x += bx.border_left_width + bx.padding.left + legend.margin.left;
        legend.y += ((bx.border_top_width - legend.height) / 2).max(0);
        below_legend = (legend.height + legend.margin.bottom - bx.border_top_width).max(0);
        set_rare!(bx, effects, legend, Some([legend.x, legend.y, legend.width, legend.height]));
        legend
    });
    let definite_parent_content_h = definite_parent_content_h.map(|height| (height - below_legend).max(0));

    // Determine which pseudo-elements exist and whether they are block-level.
    let uses_inline_run = |ps: &ComputedStyle| {
        !matches!(style.display, Display::Flex | Display::InlineFlex)
            && is_inline_decoration(ps)
    };
    let before_is_block = node_id < pseudo.before.len()
        && pseudo.before[node_id]
            .as_ref()
            .map(|ps| is_block_pseudo(ps) && !is_positioned_pseudo(ps) && !uses_inline_run(ps))
            .unwrap_or(false);
    let after_is_block = node_id < pseudo.after.len()
        && pseudo.after[node_id]
            .as_ref()
            .map(|ps| is_block_pseudo(ps) && !is_positioned_pseudo(ps) && !uses_inline_run(ps))
            .unwrap_or(false);

    let content_h = if let Some(kind) = control {
        bx.border_top_width + bx.padding.top + super::controls::content_height(dom, style, node_id, kind)
    } else if matches!(style.display, Display::Flex | Display::InlineFlex) {
        layout_flex(
            dom,
            styles,
            pseudo,
            children,
            inner_w,
            parent_height,
            &mut bx,
            images,
            viewport_w,
            definite_parent_content_h,
        )
    } else if matches!(style.display, Display::Grid | Display::InlineGrid) {
        let min_height = style.mixed.min_height_calc.and_then(resolve_height_calc).unwrap_or(style.min_height);
        let min_height = if is_border_box { min_height - vertical_non_content } else { min_height };
        let space = GridSpace {
            width: inner_w,
            height: definite_parent_content_h,
            min_height: min_height.max(0),
            max_height: style.max_height.filter(|&most| most > 0)
                .or_else(|| style.mixed.max_height_calc.and_then(resolve_height_calc))
                .map(|most| if is_border_box { (most - vertical_non_content).max(0) } else { most }),
            ..GridSpace::default()
        };
        layout_grid(dom, styles, pseudo, children, space, &mut bx, images, viewport_w)
    } else {
        // Block containers: block-level pseudo-elements go into flow via layout_children_ex.
        // This ensures ::before and ::after are properly placed within the normal flow,
        // accounting for their heights in the cursor_y progression.
        let before_box = if before_is_block {
            build_pseudo_element_box(
                pseudo.before[node_id].as_ref().unwrap(),
                inner_w,
                images,
                viewport_w,
            )
        } else {
            None
        };
        let after_box = if after_is_block {
            build_pseudo_element_box(
                pseudo.after[node_id].as_ref().unwrap(),
                inner_w,
                images,
                viewport_w,
            )
        } else {
            None
        };

        // Columns first get their content as one tall column.
        let columns = super::columns::Columns::new(style, inner_w);
        let full_width = bx.width;
        if let Some(columns) = &columns {
            bx.width -= inner_w - columns.width;
        }
        let ch = layout_children_ex_with_budget(
            dom,
            styles,
            pseudo,
            children,
            columns.map_or(inner_w, |columns| columns.width),
            &mut bx,
            node_id,
            images,
            viewport_w,
            parent_height,
            definite_parent_content_h.unwrap_or(0),
            before_box,
            after_box,
            abs_y,
            layout_budget_bottom.filter(|_| columns.is_none()),
        );

        let mut ch = ch;
        if let Some(columns) = &columns {
            bx.width = full_width;
            let most = style.max_height.filter(|&most| most > 0)
                .map(|most| if is_border_box { (most - vertical_non_content).max(0) } else { most });
            ch = super::columns::distribute(
                dom, styles, pseudo, images, viewport_w, &mut bx, node_id, columns, ch, definite_parent_content_h.or(most),
            );
        }
        // ── Parent-last-child bottom margin collapse (CSS §8.3.1) ──────────────
        // With auto height, no bottom border/padding and no BFC, the bottom
        // margin of the last in-flow child escapes the parent: it collapses
        // with the parent's own margin-bottom instead of adding content
        // height. Without this, nested containers (`<div><p>…</p></div>`)
        // accumulate spurious whitespace at their bottom edges.
        let height_is_auto = style.height.is_none()
            && style.height_pct.is_none()
            && style.mixed.height_calc.is_none()
            && forced_outer_height.is_none();
        if !super::contains_its_flow(dom, styles, node_id)
            && height_is_auto
            && cell_borders.is_none()
            && bx.padding.bottom == 0
            && !style.has_thin_padding()[1]
            && bx.border_bottom_width == 0
        {
            let mut last_margin = 0;
            let mut last = None;
            for c in bx.children.iter().rev() {
                let own = c.node_id.and_then(|id| styles.get(id));
                if c.is_out_of_flow || own.is_some_and(|style| style.float != crate::style::FloatVal::None) {
                    continue;
                }
                last_margin = last_margin.max(c.margin.bottom);
                last = Some(c);
                // An empty block at the end lets the margins before it pass.
                if !own.is_some_and(|style| super::margins_meet(c, style)) {
                    break;
                }
                last_margin = last_margin.max(c.margin.top);
            }
            if let Some(last_child) = last {
                // Only collapse when that margin actually forms the bottom
                // edge of the content (nothing else — e.g. a float or a later
                // sibling — extends below it).
                if last_margin > 0 && last_child.y + last_child.height + last_margin >= ch {
                    if last_margin > bx.margin.bottom {
                        bx.margin.bottom = last_margin;
                    }
                    // Margins that passed the top left no space here.
                    ch = (ch - last_margin).max(0);
                }
            }
        }
        ch
    };
    let content_h = content_h + below_legend;
    if let Some(legend) = legend {
        for child in bx.children.iter_mut() {
            child.y += below_legend;
        }
        bx.children.insert(0, legend);
    }

    // ---- Height resolution ----
    let explicit_h = if let Some(h) = style.height {
        Some(h)
    } else if let Some(pct) = style.height_pct {
        // Percentage heights require a definite parent height (CSS spec §10.5).
        // If parent_height == 0 (no definite height), treat as `auto`.
        if pct > 0 && parent_height > 0 {
            Some(percent_of(parent_height, pct))
        } else {
            None
        }
    } else if let Some((px100, pct100)) = style.mixed.height_calc {
        resolve_definite_block_calc((px100, pct100), parent_height)
    } else {
        None
    };

    if let Some(h) = forced_outer_height {
        bx.height = h.max(0);
    } else if cell_borders.is_some() {
        // The height of a cell is a minimum.
        let h = explicit_h.map_or(0, |h| if is_border_box { h } else { h + vertical_non_content });
        bx.height = h.max(content_h + bx.padding.bottom + bx.border_bottom_width);
    } else if let Some(h) = explicit_h {
        if is_border_box {
            bx.height = h;
        } else {
            bx.height = h + bx.padding.top + bx.padding.bottom + vertical_border;
        }
    } else if style.aspect_ratio > 0 && bx.width > 0 {
        // aspect-ratio: width / height — compute height from width.
        let across = bx.padding.left + bx.padding.right + horizontal_border;
        bx.height = super::replaced::ratio_outer_height(style, bx.width - across, (across, vertical_non_content));
        // The content is the least height (CSS Sizing 4, section 5.1.1).
        if style.min_height_auto && !style.scrolls()
            && !matches!(tag, Some(Tag::Img | Tag::Svg | Tag::Video | Tag::Canvas | Tag::Iframe))
        {
            let needed = if matches!(style.display, Display::Grid | Display::InlineGrid) {
                content_h + vertical_non_content
            } else {
                content_h + bx.padding.bottom + bx.border_bottom_width
            };
            bx.height = bx.height.max(needed);
        }
    } else if matches!(style.display, Display::Grid | Display::InlineGrid) {
        // layout_grid returns only the track extent, excluding both insets.
        bx.height = content_h + vertical_non_content;
    } else {
        // content_h from layout_children already includes border_width (top) + padding.top.
        // Add padding.bottom + border_width (bottom) to get the full outer height.
        bx.height = content_h + bx.padding.bottom + bx.border_bottom_width;
    }

    // Apply min-height / max-height.
    if let Some(mh) = style
        .max_height
        .or_else(|| style.mixed.max_height_calc.and_then(resolve_height_calc))
    {
        let max_h = if is_border_box {
            mh
        } else {
            mh + bx.padding.top + bx.padding.bottom + vertical_border
        };
        if bx.height > max_h {
            bx.height = max_h;
        }
    }
    let min_height_val = style
        .mixed.min_height_calc
        .and_then(resolve_height_calc)
        .unwrap_or(style.min_height);
    if min_height_val > 0 {
        let min_h = if is_border_box {
            min_height_val
        } else {
            min_height_val + bx.padding.top + bx.padding.bottom + vertical_border
        };
        if bx.height < min_h {
            bx.height = min_h;
        }
    }
    // The content is never smaller than nothing (CSS Sizing 3, 3.3).
    bx.height = bx.height.max(vertical_non_content);

    // A block button centers its in-flow contents in the available
    // height by default. Explicit alignment and flex/grid rules still win.
    if (!style.align_content_is_normal || tag == Some(Tag::Button))
        && !matches!(
            style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
        )
    {
        apply_block_align_content(&mut bx, style, vertical_border);
    }

    if matches!(
        style.display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    ) {
        append_out_of_flow_children(
            dom, styles, pseudo, node_id, inner_w, &mut bx, images, viewport_w,
        );
    }

    finish_position(&mut bx, style, available_width, parent_height);
    bx
}

/// `position: relative`, which does not affect the layout of the content.
pub(super) fn apply_relative_offset(bx: &mut LayoutBox, style: &ComputedStyle, available_width: i32, parent_height: i32) {
    if style.position == Position::Relative {
        let top = resolve_inset(style.top, style.mixed.top_calc, parent_height, parent_height > 0);
        let left = resolve_inset(style.left_offset, style.mixed.left_calc, available_width, true);
        let bottom = resolve_inset(
            style.bottom_offset,
            style.mixed.bottom_calc,
            parent_height,
            parent_height > 0,
        );
        let right = resolve_inset(style.right_offset, style.mixed.right_calc, available_width, true);
        let dy = top.unwrap_or_else(|| bottom.map(|v| -v).unwrap_or(0));
        let dx = left.unwrap_or_else(|| right.map(|v| -v).unwrap_or(0));
        bx.y += dy;
        bx.x += dx;
    }
}

/// A sticky box stays in the flow. Scrolling moves it, see `view`.
pub(super) fn set_sticky(bx: &mut LayoutBox, style: &ComputedStyle) {
    if style.position == Position::Sticky {
        bx.is_sticky = true;
        bx.stick_to = [style.top, style.bottom_offset];
    }
}

/// Offsets and transforms, which leave the layout of the surroundings alone.
pub(super) fn finish_position(bx: &mut LayoutBox, style: &ComputedStyle, available_width: i32, parent_height: i32) {
    apply_relative_offset(bx, style, available_width, parent_height);

    set_sticky(bx, style);

    // Apply CSS transform: translate offsets.
    apply_transform_translation(bx, style);

    if style.effects.transform_rotate != 0 || (style.effects.transform_sx, style.effects.transform_sy) != (1000, 1000) {
        bx.shift.get_or_insert([0, 0]);
    }
    // Apply CSS transform: scale.
    set_rare!(bx, effects, transform_tx_pct, style.effects.transform_tx_pct);
    set_rare!(bx, effects, transform_ty_pct, style.effects.transform_ty_pct);
    set_rare!(bx, effects, transform_sx, style.effects.transform_sx);
    set_rare!(bx, effects, transform_sy, style.effects.transform_sy);
}

pub(super) fn append_out_of_flow_children(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    available_width: i32,
    parent: &mut LayoutBox,
    images: &ImageCache,
    viewport_w: i32,
) {
    let child_ids = pseudo.children(dom, node_id);
    for &abs_id in child_ids {
        let abs_style = &styles[abs_id];
        if abs_style.display == Display::None {
            continue;
        }
        if !matches!(abs_style.position, Position::Absolute | Position::Fixed) {
            continue;
        }

        // Absolute descendants are positioned relative to the parent's
        // padding box, whose origin is directly after the border.
        let content_x = parent.border_left_width;
        let content_y = parent.border_top_width;
        let content_w =
            (parent.width - parent.padding.left - parent.padding.right - parent.border_left_width - parent.border_right_width)
                .max(0);
        let content_h =
            (parent.height - parent.padding.top - parent.padding.bottom - parent.border_top_width - parent.border_bottom_width)
                .max(0);

        // Width of the containing block if this is the box that makes it.
        // `resolve_absolute_alignment` corrects everything else.
        let left = resolve_inset(abs_style.left_offset, abs_style.mixed.left_calc, content_w, true);
        let right = resolve_inset(abs_style.right_offset, abs_style.mixed.right_calc, content_w, true);
        let shrinks = super::has_auto_width(abs_style) && (left.is_none() || right.is_none());
        let sizing_width = if shrinks {
            let available = (parent.width - parent.border_left_width - parent.border_right_width)
                .saturating_sub(left.or(right).unwrap_or(0)).max(0);
            super::measure_abs_auto_width(dom, styles, pseudo, abs_id, images, viewport_w, available)
        } else {
            content_w
        };
        let mut abs_box = build_block(
            dom, styles, pseudo, abs_id, sizing_width, images, viewport_w, content_h,
        );
        if shrinks {
            super::shrink_abs_box_to_contents(&mut abs_box);
        }

        // Where it stands without insets follows once the parent is finished.
        let static_x = content_x + parent.padding.left;
        let static_y = content_y + parent.padding.top;

        let abs_left = left;
        let abs_top = resolve_inset(abs_style.top, abs_style.mixed.top_calc, content_h, content_h > 0);
        let abs_right = right;
        let abs_bottom = resolve_inset(
            abs_style.bottom_offset,
            abs_style.mixed.bottom_calc,
            content_h,
            content_h > 0,
        );

        abs_box.x = content_x + abs_left.unwrap_or(0) + abs_box.margin.left;
        abs_box.y = content_y + abs_top.unwrap_or(0) + abs_box.margin.top;

        if abs_left.is_none() {
            if let Some(r) = abs_right {
                abs_box.x = content_x + content_w - r - abs_box.width - abs_box.margin.right;
            } else {
                abs_box.x = static_x;
            }
        }
        if abs_top.is_none() {
            if let Some(b) = abs_bottom {
                abs_box.y = content_y + content_h - b - abs_box.height - abs_box.margin.bottom;
            } else {
                abs_box.y = static_y;
            }
        }

        apply_transform_translation(&mut abs_box, abs_style);
        abs_box.is_fixed = abs_style.position == Position::Fixed;
        abs_box.is_out_of_flow = true;
        abs_box.is_positioned = true;
        abs_box.static_position_x = Some(static_x);
        abs_box.static_position_y = Some(static_y);
        abs_box.static_position_width = Some(content_w);
        abs_box.static_position_height = Some(content_h);

        let abs_order = child_ids
            .iter()
            .position(|&child_id| child_id == abs_id)
            .unwrap_or(child_ids.len());
        let insert_at = parent
            .children
            .iter()
            .position(|child| {
                child
                    .node_id
                    .and_then(|child_id| child_ids.iter().position(|&id| id == child_id))
                    .map(|child_order| child_order > abs_order)
                    .unwrap_or(false)
            })
            .unwrap_or(parent.children.len());
        parent.children.insert(insert_at, abs_box);
    }
}

/// Stretching a button moves its contents to the middle of the new height.
pub(super) fn center_stretched_button(dom: &Dom, node_id: NodeId, style: &ComputedStyle, bx: &mut LayoutBox) {
    if dom.tag(node_id) == Some(Tag::Button)
        && style.align_content_is_normal
        && !matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
    {
        let border = bx.border_top_width + bx.border_bottom_width;
        apply_block_align_content(bx, style, border);
    }
}

fn apply_block_align_content(bx: &mut LayoutBox, style: &ComputedStyle, vertical_border: i32) {
    let mut group_top = i32::MAX;
    let mut group_bottom = i32::MIN;
    for child in bx.children.iter().filter(|child| !child.is_out_of_flow) {
        group_top = group_top.min(child.y - child.margin.top);
        group_bottom = group_bottom.max(child.y + child.height + child.margin.bottom);
    }
    if group_top == i32::MAX {
        return;
    }
    let group_h = (group_bottom - group_top).max(0);
    let content_top = bx.border_top_width + bx.padding.top;
    let content_h = (bx.height - bx.padding.top - bx.padding.bottom - vertical_border).max(0);
    let free = content_h - group_h;
    let unsafe_align = style.scrolls();
    let offset = match style.align_content {
        _ if style.align_content_is_normal => free.max(0) / 2,
        AlignContent::FlexEnd => {
            if unsafe_align {
                free
            } else {
                free.max(0)
            }
        }
        AlignContent::Center => {
            if unsafe_align {
                free / 2
            } else {
                free.max(0) / 2
            }
        }
        AlignContent::SpaceAround | AlignContent::SpaceEvenly => {
            if unsafe_align {
                free / 2
            } else {
                free.max(0) / 2
            }
        }
        _ => 0,
    } + (content_top - group_top);

    if offset == 0 {
        return;
    }
    for child in &mut bx.children {
        if !child.is_out_of_flow {
            child.y += offset;
        }
    }
}

// ---------------------------------------------------------------------------
// Pseudo-element helpers
// ---------------------------------------------------------------------------

pub(super) fn is_positioned_pseudo(ps: &ComputedStyle) -> bool {
    matches!(ps.position, Position::Absolute | Position::Fixed)
}

/// A sized in-flow icon or a picture is an atomic part of the surrounding
/// line. A floated box stands beside it.
pub(super) fn is_inline_decoration(ps: &ComputedStyle) -> bool {
    generates_box(ps)
        && (matches!(ps.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
            || ps.display == Display::Inline && ps.generated.content_url.is_some()
            || ps.float != crate::style::FloatVal::None)
}

pub(super) fn is_floated(ps: &ComputedStyle) -> bool {
    generates_box(ps) && ps.float != crate::style::FloatVal::None
}

/// True if the style generates a box in the flow of its element.
pub(super) fn generates_box(ps: &ComputedStyle) -> bool {
    ps.display != Display::None
        && !is_positioned_pseudo(ps)
        && (ps.generated.content.is_some() || ps.generated.content_url.is_some())
}

/// The least width generated content needs with its margins: its longest
/// word, or its own width.
pub(super) fn generated_min_width(ps: &ComputedStyle, images: &crate::ImageCache, viewport_w: i32) -> i32 {
    if !generates_box(ps) {
        return 0;
    }
    let (_, right, _, left) = resolve_margins(ps, 0);
    let width = if ps.generated.content_url.is_some() || ps.width.is_some() && ps.display != Display::Inline {
        generated_outer_width(ps, 0, images, viewport_w)
    } else {
        let text = ps.generated.content.as_deref().unwrap_or("");
        let italic = matches!(ps.font_style, FontStyleVal::Italic);
        let font = ps.font_family.as_ref()
            .and_then(|family| crate::lookup_web_font_variant(family, ps.font_cut(), italic))
            .unwrap_or(0);
        let measure = |word: &str| super::measure_text(word, ps.font_size, font, ps.font_weight.is_bold(), italic).0;
        super::inline_edges(ps) + if ps.white_space == crate::style::WhiteSpace::Nowrap {
            measure(text)
        } else {
            text.split_ascii_whitespace().map(measure).max().unwrap_or(0)
        }
    };
    width + left + right
}

/// The style for asking which width the content wants. A share of the width
/// that depends on the answer counts as no width at all (CSS Sizing 3, 5.2.1).
pub(super) fn without_shares(ps: &ComputedStyle) -> alloc::borrow::Cow<'_, ComputedStyle> {
    let share = |calc: Option<(i32, i32)>| calc.is_some_and(|(_, pct)| pct != 0);
    let (width, max, min) = (
        ps.width_pct.is_some() || share(ps.mixed.width_calc),
        ps.max_width.is_some_and(|raw| raw < 0) || share(ps.mixed.max_width_calc),
        ps.min_width < 0 || share(ps.mixed.min_width_calc),
    );
    if !(width || max || min) {
        return alloc::borrow::Cow::Borrowed(ps);
    }
    let mut ps = ps.clone();
    if width {
        ps.width_pct = None;
        ps.mixed.width_calc = None;
    }
    if max {
        ps.max_width = None;
        ps.mixed.max_width_calc = None;
    }
    if min {
        ps.min_width = 0;
        ps.mixed.min_width_calc = None;
    }
    alloc::borrow::Cow::Owned(ps)
}

/// Whether a generated picture stands in a box with a width of its own.
/// Otherwise the box is only as large as the picture.
fn frames_picture(ps: &ComputedStyle) -> bool {
    ps.display != Display::Inline
        && ps.generated.content_url.as_deref().is_some_and(|url| !url.is_empty())
        && (ps.width.is_some() || ps.width_pct.is_some() || ps.mixed.width_calc.is_some())
}

/// A box of a given width with a picture. One without a size of its own fills
/// the width (CSS 2, 10.3.2).
fn framed_picture(
    ps: &ComputedStyle,
    available_w: i32,
    outer_width: Option<i32>,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> LayoutBox {
    let mut frame = look(None, ps);
    (frame.effects.transform_sx, frame.effects.transform_sy) = (ps.effects.transform_sx, ps.effects.transform_sy);
    frame.padding = resolve_box_padding(ps, available_w.max(0));
    let (top, right, bottom, left) = resolve_margins(ps, available_w);
    frame.margin = super::edges_from(top, right, bottom, left);
    frame.width = outer_width.unwrap_or_else(|| generated_outer_width(ps, available_w, images, viewport_w));
    let across = frame.padding.left + frame.padding.right + frame.border_left_width + frame.border_right_width;
    let down = frame.padding.top + frame.padding.bottom + frame.border_top_width + frame.border_bottom_width;

    let mut picture = LayoutBox::new(None, BoxType::Inline);
    picture.image_src = ps.generated.content_url.clone();
    let entry = picture.image_src.as_deref().and_then(|url| images.peek(url));
    (picture.width, picture.height) = entry.map_or((0, 0), |image| {
        let (w, h) = (image.width.min(65535) as i32, image.height.min(65535) as i32);
        if image.extent == crate::renderer::Extent::Ratio {
            let inner = (frame.width - across).max(0);
            (inner, (inner as i64 * h as i64 / w.max(1) as i64) as i32)
        } else {
            (w, h)
        }
    });
    picture.x = frame.border_left_width + frame.padding.left;
    picture.y = frame.border_top_width + frame.padding.top;
    picture.visibility_hidden = frame.visibility_hidden;
    frame.height = match (ps.height, ps.box_sizing) {
        (Some(height), BoxSizing::BorderBox) => height.max(down),
        (Some(height), BoxSizing::ContentBox) => height.saturating_add(down),
        _ => picture.height + down,
    };
    frame.children.push(picture);
    frame
}

/// Shrink-to-fit width of a generated border box.
pub(super) fn generated_outer_width(
    ps: &ComputedStyle,
    available_w: i32,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> i32 {
    if ps.generated.content_url.is_some() && !frames_picture(ps) {
        return build_pseudo_element_box(ps, available_w, images, viewport_w).map_or(0, |bx| bx.width) + super::inline_edges(ps);
    }
    let padding = resolve_box_padding(ps, available_w.max(0));
    let edges = padding.left + padding.right + ps.border_left.width + ps.border_right.width;
    let outer = |w: i32| match ps.box_sizing {
        BoxSizing::BorderBox => w.max(edges),
        BoxSizing::ContentBox => w.saturating_add(edges),
    };
    let share = |pct: i32| percent_of(available_w, pct);
    let limit = |raw: i32| if raw < 0 { share(-raw) } else { raw };
    let calc = |(px, pct): (i32, i32)| px / 100 + share(pct);
    let mut width = match (ps.width, ps.width_pct, ps.mixed.width_calc) {
        (Some(w), _, _) => outer(w),
        (_, Some(pct), _) => outer(share(pct)),
        (_, _, Some(value)) => outer(calc(value)),
        _ => {
            let text = ps.generated.content.as_deref().unwrap_or("");
            let text = if text.is_empty() { 0 } else {
                let italic = matches!(ps.font_style, FontStyleVal::Italic);
                let font = ps.font_family.as_ref()
                    .and_then(|family| crate::lookup_web_font_variant(family, ps.font_cut(), italic))
                    .unwrap_or(0);
                super::measure_text(text, ps.font_size, font, ps.font_weight.is_bold(), italic).0
                    + super::letter_spacing_extent(ps.letter_spacing, text)
            };
            text + first_line_indent(ps, available_w) + edges
        }
    };
    if let Some(max) = ps.mixed.max_width_calc.map(calc).or_else(|| ps.max_width.map(limit)) {
        width = width.min(outer(max));
    }
    let min = ps.mixed.min_width_calc.map(calc).unwrap_or_else(|| limit(ps.min_width));
    if min > 0 { width.max(outer(min)) } else { width }
}

fn first_line_indent(ps: &ComputedStyle, available_w: i32) -> i32 {
    ps.text_indent.saturating_add(percent_of(available_w.max(0), ps.text_indent_pct))
}

/// Put the text of a generated box where the alignment says. Needed again
/// whenever the box gets another size.
pub(super) fn place_generated_text(bx: &mut LayoutBox, ps: &ComputedStyle) {
    use crate::style::{AlignItems, JustifyContent};
    let (left, right) = (bx.border_left_width + bx.padding.left, bx.border_right_width + bx.padding.right);
    let (top, bottom) = (bx.border_top_width + bx.padding.top, bx.border_bottom_width + bx.padding.bottom);
    let content = (bx.width - left - right, bx.height - top - bottom);
    let [text] = &mut bx.children[..] else { return };
    if text.text.is_none() {
        return;
    }
    let align = |place: AlignItems| match place {
        AlignItems::Center => 1,
        AlignItems::FlexEnd => 2,
        _ => 0,
    };
    let justify = match ps.justify_content {
        JustifyContent::Center | JustifyContent::SpaceAround | JustifyContent::SpaceEvenly => 1,
        JustifyContent::FlexEnd => 2,
        _ => 0,
    };
    // An anonymous item holds the text of a flex or grid container.
    let (across, down) = match ps.display {
        Display::Flex | Display::InlineFlex if matches!(ps.flex_direction, FlexDirection::Row | FlexDirection::RowReverse) =>
            (justify, align(ps.align_items)),
        Display::Flex | Display::InlineFlex => (align(ps.align_items), justify),
        Display::Grid | Display::InlineGrid => (justify.max(align(ps.justify_items)), align(ps.align_items)),
        _ => (0, 0),
    };
    let across = if across > 0 { across } else {
        match ps.text_align {
            TextAlignVal::Center => 1,
            TextAlignVal::Right => 2,
            _ => 0,
        }
    };
    let indent = first_line_indent(ps, content.0);
    text.x = left + indent + (content.0 - indent - text.width).max(0) * across / 2;
    let line = ps.line_height;
    text.y = top + (content.1 - line).max(0) * down / 2 + (line - text.height).div_euclid(2);
}

/// A generated box that takes part in the layout of its container as an item
/// of its own, such as in a line or a flex container.
pub(super) fn build_generated_item(
    ps: &ComputedStyle,
    outer_width: i32,
    outer_height: Option<i32>,
    available_w: i32,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> LayoutBox {
    let mut bx = build_generated_box(ps, available_w, Some(outer_width), images, viewport_w)
        .unwrap_or_else(|| {
            let mut bx = LayoutBox::new(None, BoxType::Block);
            bx.width = outer_width;
            bx
        });
    if let Some(height) = outer_height {
        bx.height = height;
        place_generated_text(&mut bx, ps);
    }
    let (top, right, bottom, left) = resolve_margins(ps, available_w);
    bx.margin = super::edges_from(top, right, bottom, left);
    if bx.image_src.is_some() {
        // The box is only as large as its picture.
        let padding = resolve_box_padding(ps, available_w.max(0));
        bx.margin.left += padding.left + ps.border_left.width;
        bx.margin.right += padding.right + ps.border_right.width;
        bx.margin.top += padding.top + ps.border_top.width;
        bx.margin.bottom += padding.bottom + ps.border_bottom.width;
    }
    super::apply_transform_rotation(&mut bx, ps);
    finish_position(&mut bx, ps, available_w, 0);
    bx
}

/// Returns true if the pseudo-element's display property is block-level.
/// Inline pseudo-elements are injected into the inline flow by layout_children/layout_inline_content.
pub(super) fn is_block_pseudo(ps: &ComputedStyle) -> bool {
    is_positioned_pseudo(ps)
        || matches!(
            ps.display,
            Display::Block
                | Display::FlowRoot
                | Display::InlineBlock
                | Display::Flex
                | Display::InlineFlex
                | Display::Grid
                | Display::InlineGrid
        )
}

/// Build a LayoutBox for a `::before` or `::after` pseudo-element.
///
/// Handles all display modes:
/// - `display: block` / `display: inline-block`: creates a block box with
///   background, border, padding and optional text child.
/// - `display: inline` (default): creates an inline text box.
/// - `content: url(...)`: creates an image box.
/// - `content: ""` (empty) with block display + visual properties: creates a
///   dimensioned block (e.g., decorative lines / separators).
///
/// Returns `None` if the pseudo-element has no visible output.
pub(super) fn build_pseudo_element_box(
    ps: &ComputedStyle,
    available_w: i32,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> Option<LayoutBox> {
    let mut bx = build_generated_box(ps, available_w, None, images, viewport_w)?;
    if is_block_pseudo(ps) && !is_positioned_pseudo(ps) {
        finish_position(&mut bx, ps, available_w, 0);
    }
    Some(bx)
}

/// `outer_width` is the width of the border box if the container decides it.
/// The box is then block-level, whatever its `display` says.
fn build_generated_box(
    ps: &ComputedStyle,
    available_w: i32,
    outer_width: Option<i32>,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> Option<LayoutBox> {
    if frames_picture(ps) {
        return Some(framed_picture(ps, available_w, outer_width, images, viewport_w));
    }
    let mut content_text = ps.generated.content.as_deref().unwrap_or("");
    let is_block = outer_width.is_some() || is_block_pseudo(ps);
    // Spaces alone make no line in a box of their own. Pages write them for
    // the empty box that contains floats.
    if is_block && !matches!(ps.white_space, crate::style::WhiteSpace::Pre | crate::style::WhiteSpace::PreWrap)
        && content_text.bytes().all(|byte| byte.is_ascii_whitespace())
    {
        content_text = "";
    }
    let has_text = !content_text.is_empty();

    // URL content: render as image box
    if let Some(ref url) = ps.generated.content_url {
        if !url.is_empty() {
            let mut ib = LayoutBox::new(None, BoxType::Inline);
            ib.image_src = Some(url.clone());
            // Estimate dimensions from cache; default to icon size if not found
            let sz = images
                .peek(url.as_str())
                .map(|e| (e.width.min(65535) as i32, e.height.min(65535) as i32))
                .unwrap_or((16, 16));
            // The generated image keeps its intrinsic size, even if its
            // parent is a small overflow clip exposing a scaled sprite.
            ib.width = sz.0;
            ib.height = sz.1;
            ib.bg_color = ps.background_color;
            if !matches!(ps.display, Display::Inline) {
                super::apply_transform_rotation(&mut ib, ps);
                set_rare!(ib, effects, transform_sx, ps.effects.transform_sx);
                set_rare!(ib, effects, transform_sy, ps.effects.transform_sy);
                ib.visibility_hidden = ps.visibility != Visibility::Visible
                    || ps.effects.transform_sx == 0 || ps.effects.transform_sy == 0;
            }
            return Some(ib);
        }
    }

    let fs = ps.font_size;
    let bold = ps.font_weight.is_bold();
    let italic = matches!(ps.font_style, FontStyleVal::Italic);

    if is_block {
        // Build a block-level pseudo-element box.
        let mut pb = look(None, ps);
        (pb.effects.transform_sx, pb.effects.transform_sy) = (ps.effects.transform_sx, ps.effects.transform_sy);
        pb.padding = resolve_box_padding(ps, available_w.max(0));
        let (pmargin_top, pmargin_right, pmargin_bottom, pmargin_left) =
            resolve_margins(ps, available_w);
        pb.margin = super::edges_from(pmargin_top, pmargin_right, pmargin_bottom, pmargin_left);

        // Determine box width
        let border2 = pb.border_top_width + pb.border_bottom_width;
        let pad_h =
            pb.padding.left + pb.padding.right + pb.border_left_width + pb.border_right_width;
        let inner_for_text = (available_w - pad_h).max(0);
        if let Some(w) = outer_width {
            pb.width = w;
        } else if let Some(w) = ps.width {
            pb.width = match ps.box_sizing {
                BoxSizing::BorderBox => w.max(pad_h),
                BoxSizing::ContentBox => w.saturating_add(pad_h),
            };
        } else if ps.width_pct.is_some() {
            let pct = ps.width_pct.unwrap_or(0);
            pb.width = percent_of(available_w, pct);
        } else {
            pb.width = available_w;
        }

        // A zero content height still reserves percentage padding. This
        // is the classic responsive-media pattern for a generated block.
        let non_content = pb.padding.top + pb.padding.bottom + border2;
        let outer_height = |h: i32| match ps.box_sizing {
            BoxSizing::BorderBox => h.max(non_content),
            BoxSizing::ContentBox => h.saturating_add(non_content),
        };
        pb.height = match ps.height {
            Some(h) => outer_height(h),
            None if has_text => non_content + ps.line_height.max(0),
            None => non_content,
        };
        // Apply min/max height
        if let Some(mh) = ps.max_height {
            if pb.height > outer_height(mh) {
                pb.height = outer_height(mh);
            }
        } else if let Some((px100, 0)) = ps.mixed.max_height_calc {
            let mh = px100 / 100;
            if pb.height > outer_height(mh) {
                pb.height = outer_height(mh);
            }
        }
        let min_h = if let Some((px100, pct100)) = ps.mixed.min_height_calc {
            let _ = pct100;
            px100 / 100
        } else {
            ps.min_height
        };
        if min_h > 0 && pb.height < outer_height(min_h) {
            pb.height = outer_height(min_h);
        }

        // Add text content as inline child
        if has_text {
            let mut tb =
                LayoutBox::new_text(String::from(content_text), fs, bold, italic, ps.color);
            tb.custom_font_id = ps
                .font_family
                .as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, ps.font_cut(), italic))
                .unwrap_or(0);
            tb.bg_color = 0;
            tb.visibility_hidden = pb.visibility_hidden;
            tb.set_text_line(ps.text_line());
            tb.text_shadows.clone_from(&ps.text_shadows);
            let indent = first_line_indent(ps, available_w);
            tb.x = pb.padding.left + pb.border_left_width + indent;
            tb.y = pb.padding.top + pb.border_top_width;
            // Estimate text width/height
            let (tw, th) = super::measure_text(content_text, fs, tb.custom_font_id, bold, italic);
            // An unbreakable absolutely positioned tooltip can be much wider
            // than its originating icon. Keep its intrinsic text width when
            // resolving the padding box and percentage translations.
            let nowrap = matches!(ps.white_space, crate::style::WhiteSpace::Nowrap | crate::style::WhiteSpace::Pre);
            tb.width = if nowrap && is_positioned_pseudo(ps) && ps.width.is_none()
                && ps.width_pct.is_none() && ps.mixed.width_calc.is_none()
            {
                tw
            } else if outer_width.is_some() {
                tw
            } else {
                tw.min(inner_for_text)
            };
            tb.height = th;
            // The space above and below the font may be negative.
            tb.y += (ps.line_height - th).div_euclid(2);
            if is_positioned_pseudo(ps) && ps.width.is_none() && ps.width_pct.is_none() {
                pb.width = tb.width + indent + pad_h;
            }
            pb.children.push(tb);
            place_generated_text(&mut pb, ps);
        }

        // Skip completely empty boxes with no visual properties
        let has_visual = pb.bg_color != 0
            || pb.has_border()
            || !matches!(pb.background.image, crate::style::BackgroundImageVal::None)
            || pb.height > 0;
        if !has_visual && !has_text {
            return None;
        }

        Some(pb)
    } else {
        // Inline pseudo-element: create a text box if there is text.
        if !has_text {
            return None;
        }
        let mut tb = LayoutBox::new_text(String::from(content_text), fs, bold, italic, ps.color);
        tb.custom_font_id = ps
            .font_family
            .as_ref()
            .and_then(|family| crate::lookup_web_font_variant(family, ps.font_cut(), italic))
            .unwrap_or(0);
        tb.bg_color = ps.background_color;
        tb.visibility_hidden = ps.visibility != Visibility::Visible;
        tb.set_text_line(ps.text_line());
        tb.letter_spacing = ps.letter_spacing;
        Some(tb)
    }
}
