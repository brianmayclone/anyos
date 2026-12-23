//! Block-level layout: `build_block()` builds a block box for a single DOM node.

use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, Tag};
use crate::style::{BorderSide, TablePart, 
    resolve_inset, resolve_margins, AlignContent, BoxSizing, ComputedStyle, Direction, Display,
    FontStyleVal, FontWeight, ListStylePosition, OverflowVal, Position, PseudoStyles, TextDeco,
    Visibility,
};
use crate::ImageCache;

use super::flex::layout_flex;
use super::grid::{layout_grid, GridSpace};
use super::{
    apply_transform_translation, edges_from, font_size_px, image_dimensions, is_bold, is_italic,
    layout_children_ex_with_budget, link_href, list_marker_for,
    textarea_should_use_single_line_search, BoxType, FormFieldKind, LayoutBox,
};

// CSS percentage padding on all four sides uses the containing inline size.
pub(super) fn resolve_box_padding(style: &ComputedStyle, padding_pct_basis: i32) -> super::Edges {
    let resolve_padding = |px: i32, pct: Option<i32>| -> i32 {
        pct.map(|v| (padding_pct_basis as i64 * v as i64 / 10000) as i32)
            .unwrap_or(px)
    };
    edges_from(
        resolve_padding(style.padding_top, style.padding_top_pct),
        resolve_padding(style.padding_right, style.padding_right_pct),
        resolve_padding(style.padding_bottom, style.padding_bottom_pct),
        resolve_padding(style.padding_left, style.padding_left_pct),
    )
}

pub(super) fn resolve_definite_block_calc(calc: (i32, i32), containing_height: i32) -> Option<i32> {
    let (px100, pct100) = calc;
    if pct100 != 0 && containing_height <= 0 {
        return None;
    }
    Some((px100 / 100 + (containing_height.max(0) as i64 * pct100 as i64 / 10000) as i32).max(0))
}

fn clamp_auto_width_children_to_parent_content(parent: &mut LayoutBox, styles: &[ComputedStyle]) {
    let display = parent
        .node_id
        .and_then(|id| styles.get(id))
        .map(|s| s.display);
    // A grid item is sized against its tracks. Fixed tracks may overflow
    // a scroll container, and their children must keep the track width.
    if matches!(display, Some(Display::Grid | Display::InlineGrid)) {
        return;
    }
    let parent_tracks_inline_positions =
        matches!(display, Some(Display::Flex | Display::InlineFlex));
    let horizontal_border = parent.border_left_width + parent.border_right_width;
    let content_w =
        (parent.width - parent.padding.left - parent.padding.right - horizontal_border).max(0);
    // Child coordinates start at the outer edge. Compare with the
    // content box in the same coordinate system, including the inset.
    let content_right = parent.padding.left + parent.border_left_width + content_w;
    if content_w > 0 {
        for child in &mut parent.children {
            let auto_width = if matches!(child.box_type, BoxType::LineBox | BoxType::Anonymous) {
                true
            } else if let Some(node_id) = child.node_id {
                styles
                    .get(node_id)
                    .map(|style| {
                        let auto_or_parent_relative_width = style.width.is_none()
                            && (style.width_pct.is_none()
                                || style.width_pct.map(|pct| pct <= 10_000).unwrap_or(false))
                            && (style.width_calc.is_none()
                                || style
                                    .width_calc
                                    .map(|(_, pct)| pct > 0 && pct <= 10_000)
                                    .unwrap_or(false));
                        // Tables overflow rather than cut off their columns.
                        auto_or_parent_relative_width
                            && style.table_part == TablePart::None
                            && !style.width_max_content
                            && !style.width_min_content
                            && !style.width_fit_content
                    })
                    .unwrap_or(false)
            } else {
                false
            };
            if auto_width && !child.is_out_of_flow && child.width > content_w {
                let overflow = child.width - content_w;
                let correction = match child.text_align {
                    crate::style::TextAlignVal::Center => overflow / 2,
                    crate::style::TextAlignVal::Right => overflow,
                    _ => 0,
                };
                if correction != 0 {
                    for grandchild in &mut child.children {
                        grandchild.x -= correction;
                    }
                }
                child.width = content_w;
                // build_block already handled every descendant. Revisit
                // only the subtree whose available width actually changed.
                clamp_auto_width_children_to_parent_content(child, styles);
            } else if !parent_tracks_inline_positions
                && !matches!(parent.box_type, BoxType::LineBox)
                && !matches!(child.box_type, BoxType::Inline)
                && !child.is_out_of_flow
                && child.x > 0
                && child.width <= content_w
                && child.x + child.width > content_right
            {
                // Never apply this to inline fragments inside a line box:
                // pulling the last word of a slightly overflowing line back
                // onto its left sibling ate the word space and overlapped the
                // glyphs (bild.de article text rendered as "einemAlbtraum").
                let overflow = child.x + child.width - content_right;
                child.x -= overflow;
            }
        }
    }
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
    ordinal: Option<u32>,
    cell_borders: Option<[BorderSide; 4]>,
) -> LayoutBox {
    let fresh = || {
        build_block_fresh(
            dom, styles, pseudo, node_id, available_width, images, viewport_w, parent_height,
            abs_y, layout_budget_bottom, forced_outer_width, forced_outer_height, ordinal, cell_borders,
        )
    };
    if layout_budget_bottom.is_some() || !pseudo.reuse.accepts(node_id) {
        return fresh();
    }
    let input = super::reuse::Input {
        available_width, viewport_w, parent_height, forced_outer_width, forced_outer_height, ordinal, cell_borders,
    };
    if let Some(known) = pseudo.reuse.find(node_id, &input) {
        #[cfg(feature = "host")]
        super::reuse::verify(node_id, &known, || {
            let mut made = fresh();
            super::compute_subtree_bottom(&mut made, Some(pseudo));
            made
        });
        return known;
    }
    let mut made = fresh();
    super::compute_subtree_bottom(&mut made, Some(pseudo));
    pseudo.reuse.store(node_id, input, &made);
    made
}

/// A box with everything about its look that does not depend on its size.
pub(super) fn styled_box(dom: &Dom, node_id: NodeId, style: &ComputedStyle, ordinal: Option<u32>) -> LayoutBox {
    let mut bx = LayoutBox::new(Some(node_id), BoxType::Block);
    bx.color = style.color;
    bx.background_color_specified = style.background_color_specified;
    bx.control_text_indent = style.text_indent;
    bx.bg_color = if style.background_color_is_current {
        style.color
    } else {
        style.background_color
    };
    bx.accent_color = style.accent_color;
    bx.uses_dark_color_scheme = style.color_scheme == crate::style::ColorSchemeVal::Dark;
    bx.appearance_none = style.appearance == crate::style::AppearanceVal::None;
    bx.border_width = style.border_width;
    bx.border_color = style.border_color;
    bx.border_radius = style.border_radius;
    bx.font_size = font_size_px(style);
    bx.bold = is_bold(style);
    bx.italic = is_italic(style);
    bx.text_decoration = style.text_decoration;
    // Resolve web font ID from font-family.
    if let Some(ref family) = style.font_family {
        if let Some(wf_id) = crate::lookup_web_font_variant(family, style.font_weight.0, bx.italic) {
            bx.custom_font_id = wf_id;
        }
    }
    bx.text_align = style.text_align;
    bx.link_url = link_href(dom, node_id);
    bx.list_marker = list_marker_for(dom, node_id, style, ordinal);
    bx.list_marker_inside = style.list_style_position == ListStylePosition::Inside;
    // Overflow clipping: `hidden` and `scroll` always clip.
    // `auto` clips too (a scrollbar would hide overflow; since we don't render
    // scrollbars, we clip to prevent content from overlapping other boxes).
    bx.overflow_hidden = !matches!(style.overflow_x, OverflowVal::Visible)
        || !matches!(style.overflow_y, OverflowVal::Visible);
    // A non-invertible scale suppresses painting and hit testing of the
    // entire subtree, but the original dimensions still participate in flow.
    bx.visibility_hidden = matches!(style.visibility, Visibility::Hidden | Visibility::Collapse)
        || style.transform_sx == 0 || style.transform_sy == 0;
    bx.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    bx.opacity = style.opacity;
    bx.backdrop_filter_blur = style.backdrop_filter.blur_px;
    bx.is_positioned = style.position != Position::Static;
    // Per-side borders (litehtml-style)
    bx.border_top_width = style.border_top.width;
    bx.border_right_width = style.border_right.width;
    bx.border_bottom_width = style.border_bottom.width;
    bx.border_left_width = style.border_left.width;
    bx.border_top_color = style.border_top.color;
    bx.border_right_color = style.border_right.color;
    bx.border_bottom_color = style.border_bottom.color;
    bx.border_left_color = style.border_left.color;
    bx.border_top_left_radius = style.border_top_left_radius;
    bx.border_top_right_radius = style.border_top_right_radius;
    bx.border_bottom_right_radius = style.border_bottom_right_radius;
    bx.border_bottom_left_radius = style.border_bottom_left_radius;
    // Outline
    bx.outline_width = style.outline_width;
    bx.outline_style = style.outline_style;
    bx.outline_color = style.outline_color;
    bx.outline_offset = style.outline_offset;
    // Shadows
    bx.box_shadows = style.box_shadows.clone();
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
        || style.opacity < 255
        || style.transform_tx != 0
        || style.transform_ty != 0
        || style.transform_tx_pct != 0
        || style.transform_ty_pct != 0
        || style.transform_sx != 1000
        || style.transform_sy != 1000;
    super::apply_transform_rotation(&mut bx, style);
    // Per-side border styles
    bx.border_top_style = style.border_top.style;
    bx.border_right_style = style.border_right.style;
    bx.border_bottom_style = style.border_bottom.style;
    bx.border_left_style = style.border_left.style;
    // Filter & clip-path
    bx.filter = style.filter.clone();
    bx.clip_path = style.clip_path.clone();
    bx.clip_rect = style.clip_rect;
    // Text decoration sub-properties
    bx.text_decoration_color = style.text_decoration_color;
    bx.text_decoration_style = style.text_decoration_style;
    bx.text_decoration_thickness = style.text_decoration_thickness;
    bx.text_underline_offset = style.text_underline_offset;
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
    ordinal: Option<u32>,
    cell_borders: Option<[BorderSide; 4]>,
) -> LayoutBox {
    let style = &styles[node_id];
    let tag = dom.tag(node_id);

    if super::table::part(style) == TablePart::Table {
        let space = super::table::Space {
            available_width, parent_height, forced_width: forced_outer_width, forced_height: forced_outer_height,
        };
        return super::table::layout_table(dom, styles, pseudo, node_id, space, images, viewport_w);
    }

    let mut bx = styled_box(dom, node_id, style, ordinal);
    if let Some([top, right, bottom, left]) = cell_borders {
        bx.border_width = top.width;
        (bx.border_top_width, bx.border_top_color, bx.border_top_style) = (top.width, top.color, top.style);
        (bx.border_right_width, bx.border_right_color, bx.border_right_style) = (right.width, right.color, right.style);
        (bx.border_bottom_width, bx.border_bottom_color, bx.border_bottom_style) = (bottom.width, bottom.color, bottom.style);
        (bx.border_left_width, bx.border_left_color, bx.border_left_style) = (left.width, left.color, left.style);
    }
    let (margin_top, margin_right, margin_bottom, margin_left) =
        resolve_margins(style, available_width);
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
            Some((parent_height as i64 * pct as i64 / 10000) as i32)
        } else {
            None
        }
    } else if let Some((px100, pct100)) = style.height_calc {
        resolve_definite_block_calc((px100, pct100), parent_height)
    } else {
        None
    };

    // max-content / min-content / fit-content: measure intrinsic width.
    let intrinsic_w: Option<i32> = if style.width_max_content {
        let content_w = super::intrinsic_width(
            dom,
            styles,
            pseudo,
            node_id,
            available_width,
            images,
            viewport_w,
        );
        Some(content_w)
    } else if style.width_min_content {
        // min-content: use the minimum (longest unbreakable word).
        let content_w =
            super::intrinsic_min_width(dom, styles, pseudo, node_id, images, viewport_w);
        Some(content_w)
    } else if style.width_fit_content {
        // fit-content: min(max-content, max(min-content, available)).
        let max_w = super::intrinsic_width(
            dom,
            styles,
            pseudo,
            node_id,
            available_width,
            images,
            viewport_w,
        );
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
        Some((available_width as i64 * pct as i64 / 10000) as i32)
    } else if let Some((px100, pct100)) = style.width_calc {
        // calc(): px component (fixed-100) + pct component (fixed-100) of container width.
        let px_part = px100 / 100;
        let pct_part = (available_width as i64 * pct100 as i64 / 10000) as i32;
        Some(px_part + pct_part)
    } else if style.aspect_ratio > 0 {
        definite_h_for_aspect.map(|h| {
            let content_h = if is_border_box {
                (h - bx.padding.top - bx.padding.bottom - vertical_border).max(0)
            } else {
                h.max(0)
            };
            let content_w = content_h * style.aspect_ratio / 100;
            content_w + bx.padding.left + bx.padding.right + horizontal_border
        })
    } else {
        None
    };

    // A textarea's column count supplies only its intrinsic auto width.
    // Resolve it before min/max constraints and flex sizing, just like CSS widths.
    let explicit_w = explicit_w.or_else(|| {
        if tag != Some(Tag::Textarea) {
            return None;
        }
        let cols = dom.attr(node_id, "cols")
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(20);
        let edges = if is_border_box {
            bx.padding.left + bx.padding.right + horizontal_border
        } else {
            0
        };
        Some((cols.min(65535) * 8).max(80) + edges)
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
            (available_width as i64 * (-val) as i64 / 10000) as i32
        } else {
            val
        }
    };
    let resolve_min_max_calc = |calc: (i32, i32)| -> i32 {
        calc.0 / 100 + (available_width as i64 * calc.1 as i64 / 10000) as i32
    };
    if let Some(mw) = style
        .max_width
        .or_else(|| style.max_width_calc.map(resolve_min_max_calc))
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
    let min_width_val = if let Some(calc) = style.min_width_calc {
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

    if let Some(forced_w) = forced_outer_width {
        bx.width = forced_w.max(0);
    }

    // Clamp to available space.
    let max_allowed = available_width - bx.margin.left - bx.margin.right;
    let preserve_explicit_width = explicit_w.is_some();
    if bx.width > max_allowed && max_allowed > 0 && !preserve_explicit_width {
        bx.width = max_allowed;
    }

    // Handle margin:auto for in-flow boxes. Absolutely/fixed positioned boxes
    // resolve auto margins later together with inset constraints.
    if !matches!(style.position, Position::Absolute | Position::Fixed) {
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
        let horizontal_non_content = bx.padding.left + bx.padding.right + horizontal_border;
        let vertical_non_content = bx.padding.top + bx.padding.bottom + vertical_border;
        let resolve_specified_width = |w: i32| {
            if is_border_box {
                (w - horizontal_non_content).max(0)
            } else {
                w.max(0)
            }
        };
        let resolve_specified_height = |h: i32| {
            if is_border_box {
                (h - vertical_non_content).max(0)
            } else {
                h.max(0)
            }
        };
        let content_w = style
            .width
            .map(resolve_specified_width)
            .or_else(|| {
                style.width_pct.map(|pct| {
                    let border_box = (available_width.max(0) as i64 * pct as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            })
            .or_else(|| {
                style.width_calc.map(|(px100, pct100)| {
                    let border_box = px100 / 100
                        + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            })
            .or_else(|| {
                dom.attr(node_id, "width")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(resolve_specified_width)
            })
            .unwrap_or(300)
            .max(1);
        let content_h = style
            .height
            .map(resolve_specified_height)
            .or_else(|| {
                style.height_pct.and_then(|pct| {
                    resolve_definite_block_calc((0, pct), parent_height)
                }).map(resolve_specified_height)
            })
            .or_else(|| {
                style.height_calc.and_then(|calc| {
                    resolve_definite_block_calc(calc, parent_height)
                }).map(resolve_specified_height)
            })
            .or_else(|| {
                dom.attr(node_id, "height")
                    .and_then(|v| v.parse::<i32>().ok())
                    .map(resolve_specified_height)
            })
            .unwrap_or(150)
            .max(1);

        bx.image_src = Some(match tag {
            Some(Tag::Canvas) => crate::canvas_snapshot_key(node_id),
            Some(Tag::Video) => crate::video_snapshot_key(node_id, dom.attr(node_id, "controls").is_some()),
            _ => crate::iframe_snapshot_key(node_id),
        });
        bx.image_width = Some(content_w);
        bx.image_height = Some(content_h);
        bx.object_fit = style.object_fit;
        bx.height = content_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.width = content_w + bx.padding.left + bx.padding.right + horizontal_border;
        return bx;
    }

    // Handle <img> as block/inline-block replaced element.
    if tag == Some(Tag::Img) || dom.has_tag_name(node_id, "a-img") || style.content_url.is_some() {
        let (natural_w, natural_h) = image_dimensions(dom, node_id, available_width, images, style.content_url.as_deref());
        let mut content_w = natural_w.max(1);
        let mut content_h = natural_h.max(1);
        let horizontal_non_content = bx.padding.left + bx.padding.right + horizontal_border;
        let vertical_non_content = bx.padding.top + bx.padding.bottom + vertical_border;

        let resolve_specified_width = |w: i32| {
            if is_border_box {
                (w - horizontal_non_content).max(0)
            } else {
                w.max(0)
            }
        };
        let resolve_specified_height = |h: i32| {
            if is_border_box {
                (h - vertical_non_content).max(0)
            } else {
                h.max(0)
            }
        };

        let specified_w = style
            .width
            .map(resolve_specified_width)
            .or_else(|| {
                style.width_pct.map(|pct| {
                    let border_box = (available_width as i64 * pct as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            })
            .or_else(|| {
                style.width_calc.map(|(px100, pct100)| {
                    let border_box =
                        px100 / 100 + (available_width as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            });
        let specified_h = style
            .height
            .map(resolve_specified_height)
            .or_else(|| {
                if parent_height > 0 {
                    style.height_pct.map(|pct| {
                        let border_box = (parent_height as i64 * pct as i64 / 10000) as i32;
                        resolve_specified_height(border_box)
                    })
                } else {
                    None
                }
            })
            .or_else(|| {
                if parent_height > 0 {
                    style.height_calc.map(|(px100, pct100)| {
                        let border_box =
                            px100 / 100 + (parent_height as i64 * pct100 as i64 / 10000) as i32;
                        resolve_specified_height(border_box)
                    })
                } else {
                    None
                }
            });
        let resolved_max_h = style.max_height.map(resolve_specified_height).or_else(|| {
            if parent_height > 0 {
                style.max_height_calc.map(|(px100, pct100)| {
                    let border_box =
                        px100 / 100 + (parent_height as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_height(border_box)
                })
            } else {
                style
                    .max_height_calc
                    .map(|(px100, _)| resolve_specified_height(px100 / 100))
            }
        });
        let resolved_max_w = style
            .max_width
            .map(|value| {
                let border_box = if value < 0 {
                    (available_width.max(0) as i64 * (-value) as i64 / 10000) as i32
                } else {
                    value
                };
                resolve_specified_width(border_box)
            })
            .or_else(|| {
                style.max_width_calc.map(|(px100, pct100)| {
                    let border_box = px100 / 100
                        + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            });

        match (specified_w, specified_h) {
            (Some(w), Some(h)) => {
                content_w = w.max(1);
                content_h = h.max(1);
            }
            (Some(w), None) => {
                content_w = w.max(1);
                if natural_w > 0 {
                    content_h =
                        ((natural_h as i64 * content_w as i64) / natural_w as i64).max(1) as i32;
                }
            }
            (None, Some(h)) => {
                content_h = h.max(1);
                if natural_h > 0 {
                    content_w =
                        ((natural_w as i64 * content_h as i64) / natural_h as i64).max(1) as i32;
                }
            }
            (None, None) => {}
        }

        if let Some(max_h) = resolved_max_h {
            if content_h > max_h.max(0) {
                content_h = max_h.max(0);
                if natural_h > 0 {
                    content_w =
                        ((natural_w as i64 * content_h as i64) / natural_h as i64).max(1) as i32;
                }
            }
        }
        if let Some(max_w) = resolved_max_w {
            if content_w > max_w.max(0) {
                content_w = max_w.max(0);
                if natural_w > 0 {
                    content_h =
                        ((natural_h as i64 * content_w as i64) / natural_w as i64).max(1) as i32;
                }
            }
        }

        bx.image_src = style.content_url.clone().or_else(|| dom.image_url(node_id));
        bx.image_width = Some(content_w);
        bx.image_height = Some(content_h);
        bx.object_fit = style.object_fit;
        bx.object_position_x = style.object_position_x;
        bx.object_position_x_is_percent = style.object_position_x_is_percent;
        bx.object_position_y = style.object_position_y;
        bx.object_position_y_is_percent = style.object_position_y_is_percent;
        bx.height = content_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.width = content_w + bx.padding.left + bx.padding.right + horizontal_border;
        return bx;
    }

    // Handle inline <svg> as a replaced element: rasterised by surf into the
    // image cache under the synthetic key "__svg_<node_id>__".
    if tag == Some(Tag::Svg) {
        let key = super::svg_inline_key(node_id);
        let (w, h) = super::svg_intrinsic_dimensions(dom, images, node_id);
        let mut content_w = w.min(available_width.max(1));
        let mut content_h = if w > 0 && content_w < w {
            ((h as i64 * content_w as i64) / w as i64).max(1) as i32
        } else {
            h.max(1)
        };
        let horizontal_non_content = bx.padding.left + bx.padding.right + horizontal_border;
        let vertical_non_content = bx.padding.top + bx.padding.bottom + vertical_border;
        let resolve_specified_width = |value: i32| {
            if is_border_box {
                (value - horizontal_non_content).max(0)
            } else {
                value.max(0)
            }
        };
        let resolve_specified_height = |value: i32| {
            if is_border_box {
                (value - vertical_non_content).max(0)
            } else {
                value.max(0)
            }
        };
        let specified_w = style
            .width
            .map(resolve_specified_width)
            .or_else(|| {
                style.width_pct.map(|pct| {
                    let border_box = (available_width.max(0) as i64 * pct as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            })
            .or_else(|| {
                style.width_calc.map(|(px100, pct100)| {
                    let border_box = px100 / 100
                        + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            });
        let specified_h = style.height.map(resolve_specified_height).or_else(|| {
            style
                .height_calc
                .map(|(px100, _)| resolve_specified_height(px100 / 100))
        });
        match (specified_w, specified_h) {
            (Some(spec_w), Some(spec_h)) => {
                content_w = spec_w.max(1);
                content_h = spec_h.max(1);
            }
            (Some(spec_w), None) => {
                content_w = spec_w.max(1);
                if w > 0 {
                    content_h = ((h as i64 * content_w as i64) / w as i64).max(1) as i32;
                }
            }
            (None, Some(spec_h)) => {
                content_h = spec_h.max(1);
                if h > 0 {
                    content_w = ((w as i64 * content_h as i64) / h as i64).max(1) as i32;
                }
            }
            (None, None) => {}
        }
        let resolved_max_h = style.max_height.map(resolve_specified_height).or_else(|| {
            style
                .max_height_calc
                .map(|(px100, _)| resolve_specified_height(px100 / 100))
        });
        let resolved_max_w = style
            .max_width
            .map(|value| {
                let border_box = if value < 0 {
                    (available_width.max(0) as i64 * (-value) as i64 / 10000) as i32
                } else {
                    value
                };
                resolve_specified_width(border_box)
            })
            .or_else(|| {
                style.max_width_calc.map(|(px100, pct100)| {
                    let border_box = px100 / 100
                        + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32;
                    resolve_specified_width(border_box)
                })
            });
        if let Some(max_h) = resolved_max_h {
            if content_h > max_h.max(0) {
                content_h = max_h.max(0);
                if h > 0 {
                    content_w = ((w as i64 * content_h as i64) / h as i64).max(1) as i32;
                }
            }
        }
        if let Some(max_w) = resolved_max_w {
            if content_w > max_w.max(0) {
                content_w = max_w.max(0);
                if w > 0 {
                    content_h = ((h as i64 * content_w as i64) / w as i64).max(1) as i32;
                }
            }
        }
        bx.image_src = Some(key);
        bx.image_width = Some(content_w);
        bx.image_height = Some(content_h);
        bx.object_fit = style.object_fit;
        bx.object_position_x = style.object_position_x;
        bx.object_position_x_is_percent = style.object_position_x_is_percent;
        bx.object_position_y = style.object_position_y;
        bx.object_position_y_is_percent = style.object_position_y_is_percent;
        bx.height = content_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.width = content_w + bx.padding.left + bx.padding.right + horizontal_border;
        return bx;
    }

    // Handle replaced/form elements as flex items or block-level boxes.
    // These have intrinsic sizes that build_block wouldn't otherwise know about.
    if tag == Some(Tag::Input) {
        let input_type = dom.attr(node_id, "type").unwrap_or("text");
        let input_type_lower = input_type.to_ascii_lowercase();
        let input_type = input_type_lower.as_str();
        if input_type == "hidden" {
            bx.width = 0;
            bx.height = 0;
            return bx;
        }
        let control_height = |fallback: i32| match style.height {
            Some(h) if is_border_box => h.max(vertical_non_content),
            h => h.unwrap_or(fallback).saturating_add(vertical_non_content),
        };
        match input_type {
            "checkbox" => {
                let sz = if let Some(h) = style.height { h } else { 16 };
                bx.width = if let Some(w) = style.width { w } else { sz };
                bx.height = sz + bx.padding.top + bx.padding.bottom + vertical_border;
                bx.form_field = Some(FormFieldKind::Checkbox);
                bx.form_checked = dom.attr(node_id, "checked").is_some();
                bx.form_disabled = dom.attr(node_id, "disabled").is_some();
            }
            "radio" => {
                let sz = if let Some(h) = style.height { h } else { 16 };
                bx.width = if let Some(w) = style.width { w } else { sz };
                bx.height = sz + bx.padding.top + bx.padding.bottom + vertical_border;
                bx.form_field = Some(FormFieldKind::Radio);
                bx.form_checked = dom.attr(node_id, "checked").is_some();
                bx.form_disabled = dom.attr(node_id, "disabled").is_some();
            }
            "submit" | "button" => {
                bx.height = control_height(30);
                bx.form_field = Some(if input_type == "button" {
                    FormFieldKind::ButtonEl
                } else {
                    FormFieldKind::Submit
                });
                bx.form_value = dom.attr(node_id, "value").map(|s| String::from(s));
                bx.text = bx
                    .form_value
                    .clone()
                    .or_else(|| Some(String::from("Submit")));
            }
            "reset" => {
                bx.height = control_height(30);
                bx.form_field = Some(FormFieldKind::Reset);
                bx.form_value = dom.attr(node_id, "value").map(|s| String::from(s));
                bx.text = bx
                    .form_value
                    .clone()
                    .or_else(|| Some(String::from("Reset")));
            }
            "password" => {
                bx.height = control_height(28);
                bx.form_field = Some(FormFieldKind::Password);
                bx.form_placeholder = dom.attr(node_id, "placeholder").map(|s| String::from(s));
            }
            "range" => {
                bx.width = if let Some(w) = style.width { w } else { 200 };
                bx.height = control_height(28);
                bx.form_field = Some(FormFieldKind::Range);
                bx.form_disabled = dom.attr(node_id, "disabled").is_some();
                // Compute percentage and encode as 0..1000 in form_value.
                let min_v: f32 = dom
                    .attr(node_id, "min")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let max_v: f32 = dom
                    .attr(node_id, "max")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(100.0);
                let cur_v: f32 = dom
                    .attr(node_id, "value")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(50.0);
                let pct = if max_v > min_v {
                    ((cur_v - min_v) / (max_v - min_v)).min(1.0).max(0.0)
                } else {
                    0.5
                };
                let pct_i = (pct * 1000.0) as i32;
                let mut val_str = String::new();
                if pct_i >= 1000 {
                    val_str.push('X');
                } else {
                    val_str.push((b'0' + (pct_i / 100 % 10) as u8) as char);
                    val_str.push((b'0' + (pct_i / 10 % 10) as u8) as char);
                    val_str.push((b'0' + (pct_i % 10) as u8) as char);
                }
                bx.form_value = Some(val_str);
            }
            _ => {
                bx.height = control_height(28);
                let kind = match input_type {
                    "number" => FormFieldKind::Number,
                    "color" => FormFieldKind::Color,
                    "file" => FormFieldKind::File,
                    "date" => FormFieldKind::Date,
                    "time" => FormFieldKind::Time,
                    "datetime-local" => FormFieldKind::DatetimeLocal,
                    "month" => FormFieldKind::Month,
                    "week" => FormFieldKind::Week,
                    _ => FormFieldKind::TextInput,
                };
                bx.form_field = Some(kind);
                bx.form_is_search = input_type == "search";
                bx.form_placeholder = dom.attr(node_id, "placeholder").map(|s| String::from(s));
                bx.form_value = dom.attr(node_id, "value").map(|s| String::from(s));
                bx.form_disabled = dom.attr(node_id, "disabled").is_some();
                bx.form_readonly = dom.attr(node_id, "readonly").is_some();
                bx.form_required = dom.attr(node_id, "required").is_some();
            }
        }
        return bx;
    }
    if tag == Some(Tag::Button) && super::button_uses_native_control(dom, node_id, &styles[node_id]) {
        let btn_h = if let Some(h) = style.height { h } else { 45 };
        bx.height = btn_h + bx.padding.top + bx.padding.bottom + vertical_border;
        // Extract button text from children.
        let text = dom.visible_text_content(node_id);
        let label = text.trim();
        if !label.is_empty() {
            bx.text = Some(String::from(label));
        }
        let btn_type = dom.attr(node_id, "type").unwrap_or("submit");
        bx.form_field = Some(match btn_type {
            "button" => FormFieldKind::ButtonEl,
            "reset" => FormFieldKind::Reset,
            _ => FormFieldKind::Submit,
        });
        return bx;
    }
    if tag == Some(Tag::Textarea) {
        let rows = dom
            .attr(node_id, "rows")
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(2);
        let ta_h = if let Some(h) = style.height {
            h
        } else {
            (rows * 18).max(28)
        };
        bx.height = ta_h + bx.padding.top + bx.padding.bottom + vertical_border;
        bx.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
        bx.form_value = dom.attr(node_id, "value").map(String::from).or_else(|| {
            let text = dom.text_content(node_id);
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(String::from(trimmed))
            }
        });
        if textarea_should_use_single_line_search(dom, node_id) {
            let input_h = if let Some(h) = style.height { h } else { 28 };
            bx.height = input_h + bx.padding.top + bx.padding.bottom + vertical_border;
            bx.form_field = Some(FormFieldKind::TextInput);
            bx.form_is_search = false;
            bx.form_disabled = dom.attr(node_id, "disabled").is_some();
            bx.form_readonly = dom.attr(node_id, "readonly").is_some();
            bx.form_required = dom.attr(node_id, "required").is_some();
        } else {
            bx.form_field = Some(FormFieldKind::Textarea);
        }
        return bx;
    }

    // list-style-position: inside — reserve MARKER_W px at the start of the
    // content area so that inline children begin after the marker.
    // The renderer compensates by drawing the marker at padding.left - MARKER_W.
    const MARKER_W: i32 = 20;
    if bx.list_marker_inside && bx.list_marker.is_some() {
        bx.padding.left += MARKER_W;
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
        && style.height_calc.is_none()
    {
        resolve_inset(style.top, style.top_calc, parent_height, true)
            .zip(resolve_inset(style.bottom_offset, style.bottom_calc, parent_height, true))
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
            let resolved_h = (parent_height as i64 * pct as i64 / 10000) as i32;
            Some(if is_border_box {
                resolved_h
            } else {
                resolved_h + vertical_non_content
            })
        } else {
            None
        }
    } else if let Some(calc) = style.height_calc {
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
        let ar_h = inner_w * 100 / style.aspect_ratio;
        Some(ar_h + vertical_non_content)
    } else {
        None
    };
    let definite_parent_content_h = explicit_outer_height_hint.map(|mut outer_h| {
        if let Some(mh) = style
            .max_height
            .or_else(|| style.max_height_calc.and_then(resolve_height_calc))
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
            .min_height_calc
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
    let children = pseudo.children(dom, node_id);

    // Determine which pseudo-elements exist and whether they are block-level.
    let uses_inline_run = |ps: &ComputedStyle| {
        !children.is_empty()
            && !matches!(style.display, Display::Flex | Display::InlineFlex)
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

    let content_h = if matches!(style.display, Display::Flex | Display::InlineFlex) {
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
        let min_height = style.min_height_calc.and_then(resolve_height_calc).unwrap_or(style.min_height);
        let min_height = if is_border_box { min_height - vertical_non_content } else { min_height };
        let space = GridSpace {
            width: inner_w,
            height: definite_parent_content_h,
            min_height: min_height.max(0),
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

        let ch = layout_children_ex_with_budget(
            dom,
            styles,
            pseudo,
            children,
            inner_w,
            &mut bx,
            node_id,
            images,
            viewport_w,
            parent_height,
            definite_parent_content_h.unwrap_or(0),
            before_box,
            after_box,
            abs_y,
            layout_budget_bottom,
        );

        let mut ch = ch;
        // ── Parent-last-child bottom margin collapse (CSS §8.3.1) ──────────────
        // With auto height, no bottom border/padding and no BFC, the bottom
        // margin of the last in-flow child escapes the parent: it collapses
        // with the parent's own margin-bottom instead of adding content
        // height. Without this, nested containers (`<div><p>…</p></div>`)
        // accumulate spurious whitespace at their bottom edges.
        let height_is_auto = style.height.is_none()
            && style.height_pct.is_none()
            && style.height_calc.is_none()
            && forced_outer_height.is_none();
        if !super::establishes_block_formatting_context(style)
            && height_is_auto
            && cell_borders.is_none()
            && bx.padding.bottom == 0
            && bx.border_bottom_width == 0
        {
            if let Some(last_child) = bx.children.iter().rev().find(|c| !c.is_out_of_flow) {
                let last_margin = last_child.margin.bottom.max(0);
                // Only collapse when that margin actually forms the bottom
                // edge of the content (nothing else — e.g. a float or a later
                // sibling — extends below it).
                if last_margin > 0 && last_child.y + last_child.height + last_margin >= ch {
                    if last_margin > bx.margin.bottom {
                        bx.margin.bottom = last_margin;
                    }
                    ch -= last_margin;
                }
            }
        }
        ch
    };

    // ---- Height resolution ----
    let explicit_h = if let Some(h) = style.height {
        Some(h)
    } else if let Some(pct) = style.height_pct {
        // Percentage heights require a definite parent height (CSS spec §10.5).
        // If parent_height == 0 (no definite height), treat as `auto`.
        if pct > 0 && parent_height > 0 {
            Some((parent_height as i64 * pct as i64 / 10000) as i32)
        } else {
            None
        }
    } else if let Some((px100, pct100)) = style.height_calc {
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
        // aspect_ratio is stored as (w/h) * 100, so height = width * 100 / aspect_ratio.
        let content_w = bx.width - bx.padding.left - bx.padding.right - horizontal_border;
        let ar_h = content_w * 100 / style.aspect_ratio;
        bx.height = ar_h + bx.padding.top + bx.padding.bottom + vertical_border;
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
        .or_else(|| style.max_height_calc.and_then(resolve_height_calc))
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
        .min_height_calc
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
    clamp_auto_width_children_to_parent_content(&mut bx, styles);

    finish_position(&mut bx, style, available_width, parent_height);
    bx
}

/// Offsets and transforms, which leave the layout of the surroundings alone.
pub(super) fn finish_position(bx: &mut LayoutBox, style: &ComputedStyle, available_width: i32, parent_height: i32) {
    // Apply position:relative offset (does not affect child layout).
    if style.position == Position::Relative {
        let top = resolve_inset(style.top, style.top_calc, parent_height, parent_height > 0);
        let left = resolve_inset(style.left_offset, style.left_calc, available_width, true);
        let bottom = resolve_inset(
            style.bottom_offset,
            style.bottom_calc,
            parent_height,
            parent_height > 0,
        );
        let right = resolve_inset(style.right_offset, style.right_calc, available_width, true);
        let dy = top.unwrap_or_else(|| bottom.map(|v| -v).unwrap_or(0));
        let dx = left.unwrap_or_else(|| right.map(|v| -v).unwrap_or(0));
        bx.y += dy;
        bx.x += dx;
    }

    // position:sticky — behaves like position:relative in layout (in-flow),
    // but the renderer clamps the element to sticky_top when scrolled past.
    if style.position == Position::Sticky {
        bx.is_sticky = true;
        bx.sticky_top = style.top.unwrap_or(0);
        // Stay in normal flow (no is_fixed, no absolute repositioning).
    }

    // Apply CSS transform: translate offsets.
    apply_transform_translation(bx, style);

    // Apply CSS transform: scale.
    bx.transform_tx_pct = style.transform_tx_pct;
    bx.transform_ty_pct = style.transform_ty_pct;
    bx.transform_sx = style.transform_sx;
    bx.transform_sy = style.transform_sy;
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
    let parent_style = &styles[node_id];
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

        // An absolutely positioned flex group anchored on only one
        // horizontal side uses shrink-to-fit even in flex/grid parents.
        // Lay its children out at that width before resolving the inset.
        let left = resolve_inset(abs_style.left_offset, abs_style.left_calc, content_w, true);
        let right = resolve_inset(abs_style.right_offset, abs_style.right_calc, content_w, true);
        let sizing_width = if abs_style.position == Position::Absolute
            && matches!(abs_style.display, Display::Flex | Display::InlineFlex)
            && abs_style.width.is_none() && abs_style.width_pct.is_none()
            && abs_style.width_calc.is_none() && left.is_some() != right.is_some()
        {
            let available = content_w.saturating_sub(left.or(right).unwrap_or(0)).max(0);
            super::measure_abs_auto_width(dom, styles, pseudo, abs_id, images, viewport_w, available)
        } else {
            content_w
        };
        let mut abs_box = build_block(
            dom, styles, pseudo, abs_id, sizing_width, images, viewport_w, content_h,
        );

        let mut static_x = content_x;
        let mut static_y = content_y;

        match parent_style.display {
            Display::Flex | Display::InlineFlex => {
                if matches!(
                    parent_style.flex_direction,
                    crate::style::FlexDirection::Row | crate::style::FlexDirection::RowReverse
                ) {
                    static_y += match abs_style.align_self.unwrap_or(parent_style.align_items) {
                        crate::style::AlignItems::Center => (content_h - abs_box.height).max(0) / 2,
                        crate::style::AlignItems::FlexEnd => (content_h - abs_box.height).max(0),
                        _ => 0,
                    };
                } else {
                    static_x += match abs_style.align_self.unwrap_or(parent_style.align_items) {
                        crate::style::AlignItems::Center => (content_w - abs_box.width).max(0) / 2,
                        crate::style::AlignItems::FlexEnd => (content_w - abs_box.width).max(0),
                        _ => 0,
                    };
                }
            }
            Display::Grid | Display::InlineGrid => {
                static_x += match abs_style.justify_self.unwrap_or(parent_style.justify_items) {
                    crate::style::AlignItems::Center => (content_w - abs_box.width).max(0) / 2,
                    crate::style::AlignItems::FlexEnd => (content_w - abs_box.width).max(0),
                    _ => 0,
                };
                static_y += match abs_style.align_self.unwrap_or(parent_style.align_items) {
                    crate::style::AlignItems::Center => (content_h - abs_box.height).max(0) / 2,
                    crate::style::AlignItems::FlexEnd => (content_h - abs_box.height).max(0),
                    _ => 0,
                };
            }
            _ => {}
        }

        let abs_left = left;
        let abs_top = resolve_inset(abs_style.top, abs_style.top_calc, content_h, content_h > 0);
        let abs_right = right;
        let abs_bottom = resolve_inset(
            abs_style.bottom_offset,
            abs_style.bottom_calc,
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
    let unsafe_align = !matches!(style.overflow_y, OverflowVal::Visible);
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

/// A sized in-flow icon is an atomic part of the surrounding line.
pub(super) fn is_inline_decoration(ps: &ComputedStyle) -> bool {
    matches!(ps.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
        && !is_positioned_pseudo(ps)
        && ps.content.is_some()
        && ps.content_url.is_none()
}

/// True if the style generates a box in the flow of its element.
pub(super) fn generates_box(ps: &ComputedStyle) -> bool {
    ps.display != Display::None
        && !is_positioned_pseudo(ps)
        && (ps.content.is_some() || ps.content_url.is_some())
}

/// Shrink-to-fit width of a generated border box.
pub(super) fn generated_outer_width(
    ps: &ComputedStyle,
    available_w: i32,
    images: &crate::ImageCache,
    viewport_w: i32,
) -> i32 {
    if ps.content_url.is_some() {
        return build_pseudo_element_box(ps, available_w, images, viewport_w).map_or(0, |bx| bx.width);
    }
    let padding = resolve_box_padding(ps, available_w.max(0));
    let edges = padding.left + padding.right + ps.border_left.width + ps.border_right.width;
    let outer = |w: i32| match ps.box_sizing {
        BoxSizing::BorderBox => w.max(edges),
        BoxSizing::ContentBox => w.saturating_add(edges),
    };
    let share = |pct: i32| (available_w as i64 * pct as i64 / 10000) as i32;
    let limit = |raw: i32| if raw < 0 { share(-raw) } else { raw };
    let calc = |(px, pct): (i32, i32)| px / 100 + share(pct);
    let mut width = match (ps.width, ps.width_pct, ps.width_calc) {
        (Some(w), _, _) => outer(w),
        (_, Some(pct), _) => outer(share(pct)),
        (_, _, Some(value)) => outer(calc(value)),
        _ => {
            let text = ps.content.as_deref().unwrap_or("");
            let text = if text.is_empty() { 0 } else {
                let italic = matches!(ps.font_style, FontStyleVal::Italic);
                let font = ps.font_family.as_ref()
                    .and_then(|family| crate::lookup_web_font_variant(family, ps.font_weight.0, italic))
                    .unwrap_or(0);
                super::measure_text(text, ps.font_size.max(1), font, ps.font_weight.is_bold(), italic).0
                    + super::letter_spacing_extent(ps.letter_spacing, text)
            };
            text + edges
        }
    };
    if let Some(max) = ps.max_width_calc.map(calc).or_else(|| ps.max_width.map(limit)) {
        width = width.min(outer(max));
    }
    let min = ps.min_width_calc.map(calc).unwrap_or_else(|| limit(ps.min_width));
    if min > 0 { width.max(outer(min)) } else { width }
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
    }
    let (top, right, bottom, left) = resolve_margins(ps, available_w);
    bx.margin = super::edges_from(top, right, bottom, left);
    super::apply_transform_rotation(&mut bx, ps);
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
    build_generated_box(ps, available_w, None, images, viewport_w)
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
    let content_text = ps.content.as_deref().unwrap_or("");
    let has_text = !content_text.is_empty();
    let is_block = outer_width.is_some() || is_block_pseudo(ps);

    // URL content: render as image box
    if let Some(ref url) = ps.content_url {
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
                ib.transform_sx = ps.transform_sx;
                ib.transform_sy = ps.transform_sy;
                ib.visibility_hidden = ps.visibility != Visibility::Visible
                    || ps.transform_sx == 0 || ps.transform_sy == 0;
            }
            return Some(ib);
        }
    }

    let fs = if ps.font_size > 0 { ps.font_size } else { 16 };
    let bold = ps.font_weight.is_bold();
    let italic = matches!(ps.font_style, FontStyleVal::Italic);

    if is_block {
        // Build a block-level pseudo-element box.
        let mut pb = LayoutBox::new(None, BoxType::Block);
        pb.visibility_hidden = ps.visibility != Visibility::Visible;
        (pb.transform_sx, pb.transform_sy) = (ps.transform_sx, ps.transform_sy);
        pb.color = ps.color;
        pb.bg_color = if ps.background_color_is_current {
            ps.color
        } else {
            ps.background_color
        };
        pb.font_size = fs;
        pb.bold = bold;
        pb.italic = italic;
        pb.appearance_none = ps.appearance == crate::style::AppearanceVal::None;
        pb.text_decoration = ps.text_decoration;
        pb.border_width = ps.border_width;
        pb.border_color = ps.border_color;
        pb.border_top_width = ps.border_top.width;
        pb.border_right_width = ps.border_right.width;
        pb.border_bottom_width = ps.border_bottom.width;
        pb.border_left_width = ps.border_left.width;
        pb.border_top_color = ps.border_top.color;
        pb.border_right_color = ps.border_right.color;
        pb.border_bottom_color = ps.border_bottom.color;
        pb.border_left_color = ps.border_left.color;
        pb.border_top_style = ps.border_top.style;
        pb.border_right_style = ps.border_right.style;
        pb.border_bottom_style = ps.border_bottom.style;
        pb.border_left_style = ps.border_left.style;
        pb.border_top_left_radius = ps.border_top_left_radius;
        pb.border_top_right_radius = ps.border_top_right_radius;
        pb.border_bottom_right_radius = ps.border_bottom_right_radius;
        pb.border_bottom_left_radius = ps.border_bottom_left_radius;
        pb.border_radius = ps.border_radius;
        pb.padding = resolve_box_padding(ps, available_w.max(0));
        let (pmargin_top, pmargin_right, pmargin_bottom, pmargin_left) =
            resolve_margins(ps, available_w);
        pb.margin = super::edges_from(pmargin_top, pmargin_right, pmargin_bottom, pmargin_left);
        pb.set_image_layers(ps, ps);
        pb.opacity = ps.opacity;
        pb.z_index = ps.z_index;
        pb.z_index_auto = ps.z_index_auto;
        pb.letter_spacing = ps.letter_spacing;
        pb.text_align = ps.text_align;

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
            pb.width = (available_w as i64 * pct as i64 / 10000) as i32;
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
            None if has_text => non_content + fs + 4,
            None => non_content,
        };
        // Apply min/max height
        if let Some(mh) = ps.max_height {
            if pb.height > outer_height(mh) {
                pb.height = outer_height(mh);
            }
        } else if let Some((px100, pct100)) = ps.max_height_calc {
            let _ = pct100;
            let mh = px100 / 100;
            if pb.height > outer_height(mh) {
                pb.height = outer_height(mh);
            }
        }
        let min_h = if let Some((px100, pct100)) = ps.min_height_calc {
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
                .and_then(|family| crate::lookup_web_font_variant(family, ps.font_weight.0, italic))
                .unwrap_or(0);
            tb.bg_color = 0;
            tb.visibility_hidden = pb.visibility_hidden;
            tb.text_decoration = ps.text_decoration;
            tb.x = pb.padding.left + pb.border_left_width;
            tb.y = pb.padding.top + pb.border_top_width;
            // Estimate text width/height
            let (tw, th) = super::measure_text(content_text, fs, tb.custom_font_id, bold, italic);
            // An unbreakable absolutely positioned tooltip can be much wider
            // than its originating icon. Keep its intrinsic text width when
            // resolving the padding box and percentage translations.
            let nowrap = matches!(ps.white_space, crate::style::WhiteSpace::Nowrap | crate::style::WhiteSpace::Pre);
            tb.width = if nowrap && is_positioned_pseudo(ps) && ps.width.is_none()
                && ps.width_pct.is_none() && ps.width_calc.is_none()
            {
                tw
            } else if outer_width.is_some() {
                tw
            } else {
                tw.min(inner_for_text)
            };
            tb.height = th.max(fs + 2);
            if ps.height.is_none() {
                pb.height = pb
                    .height
                    .max(tb.y + tb.height + pb.padding.bottom + pb.border_bottom_width);
            }
            if is_positioned_pseudo(ps) && ps.width.is_none() && ps.width_pct.is_none() {
                pb.width = tb.width + pad_h;
            }
            pb.children.push(tb);
        }

        // Skip completely empty boxes with no visual properties
        let has_visual = pb.bg_color != 0
            || pb.border_top_width > 0
            || pb.border_right_width > 0
            || pb.border_bottom_width > 0
            || pb.border_left_width > 0
            || pb.border_width > 0
            || !matches!(pb.background_image, crate::style::BackgroundImageVal::None)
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
            .and_then(|family| crate::lookup_web_font_variant(family, ps.font_weight.0, italic))
            .unwrap_or(0);
        tb.bg_color = ps.background_color;
        tb.visibility_hidden = ps.visibility != Visibility::Visible;
        tb.text_decoration = ps.text_decoration;
        tb.letter_spacing = ps.letter_spacing;
        Some(tb)
    }
}
