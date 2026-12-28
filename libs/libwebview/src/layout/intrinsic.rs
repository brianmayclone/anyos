//! Widths that follow from the content.

use super::*;

/// The width of the border box, unless the box finds it on its own.
/// Percentages refer to the containing block of the width `basis`.
pub(super) fn fitting_width(
    dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId, available: i32, basis: i32,
    images: &ImageCache, viewport_w: i32,
) -> Option<i32> {
    let style = &styles[id];
    let by_ratio = style.aspect_ratio > 0 && (style.height_pct.is_some() || style.mixed.height_calc.is_some());
    if !has_auto_width(style) || by_ratio || table::part(style) == crate::style::TablePart::Table
        || matches!(dom.tag(id), Some(Tag::Input | Tag::Select | Tag::Textarea))
    {
        return None;
    }
    let (_, right, _, left) = resolve_margins(style, basis);
    let inner = available - left - right;
    let width = filled_width(dom, id, images, style, available).unwrap_or_else(|| {
        let padding = block::resolve_box_padding(style, basis);
        let percent = padding.left + padding.right - style.padding_left - style.padding_right;
        content_size(dom, styles, pseudo, id, images, viewport_w, ContentSize::Fit, inner - percent) + percent
    });
    let width = flex::clamp_outer_width(style, width, inline_edges(style), basis);
    let keyword = |kind| content_size(dom, styles, pseudo, id, images, viewport_w, kind, inner);
    let width = style.max_width_content.map_or(width, |kind| width.min(keyword(kind)));
    Some(style.min_width_content.map_or(width, |kind| width.max(keyword(kind))))
}

/// Compute max-content width (natural width with no wrapping) for a DOM node.
/// Used by `width: max-content`. Delegates to the flex measure helper.
pub(crate) fn intrinsic_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    flex::max_content_width(dom, styles, pseudo, node_id, images, viewport_w).max(0)
}

/// Neither a length nor one of the keywords for the size of the content.
pub(super) fn has_auto_width(style: &ComputedStyle) -> bool {
    style.width.is_none() && style.width_pct.is_none() && style.mixed.width_calc.is_none()
        && !style.width_fit_content && !style.width_min_content && !style.width_max_content
}

/// Compute min-content width (minimum width without breaking words) for a DOM node.
/// Used by `width: min-content`. Approximated as the longest single text word.
pub(crate) fn intrinsic_min_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    measure_min_content(dom, styles, pseudo, node_id, images, viewport_w)
}

/// Outer width that `min-content`, `max-content` or `fit-content` stands for.
pub(crate) fn content_size(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    kind: ContentSize,
    available: i32,
) -> i32 {
    let min = || measure_min_content(dom, styles, pseudo, node_id, images, viewport_w);
    let max = || flex::max_content_width(dom, styles, pseudo, node_id, images, viewport_w);
    match kind {
        ContentSize::Min => min(),
        ContentSize::Max => max(),
        ContentSize::Fit => max().min(available).max(min()),
    }
}

/// Recursively measure the minimum content width (longest unbreakable run).
/// Padding and borders at the left and right of a box.
pub(crate) fn inline_edges(style: &ComputedStyle) -> i32 {
    style.padding_left + style.padding_right + style.border_left.width + style.border_right.width
}

/// The content of a size container does not decide its width (CSS Containment 3,
/// section 3.2). Otherwise a query could change its own answer.
pub(super) fn contains_inline_size(style: &ComputedStyle) -> bool {
    style.container_type != crate::style::ContainerTypeVal::Normal && style.display != Display::Inline
}

pub(super) fn measure_min_content(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
) -> i32 {
    pseudo.reuse.width(node_id, true, viewport_w, || {
        let width = min_content_width(dom, styles, pseudo, node_id, images, viewport_w, true);
        let style = &styles[node_id];
        if style.min_width_content != Some(ContentSize::Max) || !takes_width(dom, styles, pseudo, node_id)
            || matches!(dom.nodes[node_id].node_type, crate::dom::NodeType::Text(_)) || style.display == Display::None
        {
            return width;
        }
        width.max(flex::measure_max_content(dom, styles, pseudo, node_id, images, viewport_w))
    })
}

/// The minimum content width of a box without regard to its own `width`
/// (Flexbox 1, section 4.5: content size suggestion).
pub(crate) fn content_min_width(
    dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId, images: &ImageCache, viewport_w: i32,
) -> i32 {
    if styles[node_id].width.is_none() {
        return measure_min_content(dom, styles, pseudo, node_id, images, viewport_w);
    }
    min_content_width(dom, styles, pseudo, node_id, images, viewport_w, false)
}

/// Sizes do not apply to inline boxes, unless they are replaced or act as
/// blocks: floats, positioned boxes and the items of flex and grid
/// containers (CSS 2, section 10.3.1, and CSS Display 3, section 2.7).
pub(super) fn takes_width(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    let style = &styles[node_id];
    is_block_container(dom, styles, pseudo, node_id)
        || style.generated.content_url.is_some()
        || matches!(dom.tag(node_id), Some(
            Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Input
                | Tag::Textarea | Tag::Select | Tag::Button
        ))
}

/// Whether an element stands for itself instead of being a part of a line.
pub(super) fn is_block_container(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    let style = &styles[node_id];
    let is_item = || {
        pseudo.flat.slots.box_parent(dom, styles, node_id).and_then(|id| styles.get(id)).is_some_and(|style| matches!(
            style.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid))
    };
    style.display != Display::Inline
        || style.float != crate::style::FloatVal::None
        || matches!(style.position, Position::Absolute | Position::Fixed)
        || is_item()
}

pub(super) fn min_content_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    sized: bool,
) -> i32 {
    use crate::dom::NodeType;
    let st = &styles[node_id];
    if st.display == Display::None {
        return 0;
    }

    match table::part(st) {
        TablePart::Table => return table::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w, true),
        TablePart::Column | TablePart::ColumnGroup => return 0,
        _ => {}
    }

    // Replaced elements with a percentage size may shrink to nothing, also
    // next to a fixed width (CSS Sizing 3, section 5.2.2).
    let replaced = matches!(dom.tag(node_id), Some(Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe))
        || dom.has_tag_name(node_id, "a-img");
    if replaced && (st.width_pct.is_some() || st.mixed.width_calc.is_some_and(|(_, pct)| pct != 0) || st.max_width.is_some_and(|max| max < 0)
        || filling_width(dom, node_id, images, st, 0, None).is_some())
    {
        return inline_edges(st);
    }

    // An explicit width is the min-content width. Cells combine both.
    if let Some(w) = st.width.filter(|&w| sized && w >= 0 && st.table_part != TablePart::Cell && takes_width(dom, styles, pseudo, node_id)) {
        let edges = st.padding_left + st.padding_right + st.border_left.width + st.border_right.width;
        return if st.box_sizing == BoxSizing::BorderBox { w.max(edges) } else { w.saturating_add(edges) };
    }
    let pad_border = inline_edges(st);
    if let Some(width) = controls::content_width(dom, st, node_id).filter(|_| !sized) {
        return width.saturating_add(pad_border);
    }
    if let Some(w) = intrinsic_form_control_width(dom, styles, node_id, true) {
        return w;
    }

    if contains_inline_size(st) {
        return pad_border;
    }

    if let NodeType::Text(ref text) = dom.nodes[node_id].node_type {
        if is_inside_svg(dom, node_id) {
            return 0;
        }
        let extra = pseudo.letters.extra_width(node_id, st, images, viewport_w);
        // Preformatted lines end only at line feeds.
        if matches!(st.white_space, crate::style::WhiteSpace::Nowrap | crate::style::WhiteSpace::Pre) {
            return flex::measure_max_content(dom, styles, pseudo, node_id, images, viewport_w);
        }
        // Find the longest word (non-breaking run).
        let fs = st.font_size;
        let bold = st.font_weight.is_bold();
        let italic = matches!(st.font_style, crate::style::FontStyleVal::Italic);
        let mut max_w = 0i32;
        let custom_font_id = st
            .font_family
            .as_ref()
            .and_then(|family| crate::lookup_web_font_variant(family, st.font_cut(), italic))
            .unwrap_or(0);
        // Lines may break between any two characters.
        if long_words::breaks_anywhere(st) {
            let mut glyph = [0; 4];
            return text.chars().filter(|c| !c.is_whitespace()).take(64)
                .map(|c| measure_text(c.encode_utf8(&mut glyph), fs, custom_font_id, bold, italic).0)
                .max().unwrap_or(0);
        }
        // The lines of a long text measure the same words.
        let mut known = (text.len() > 48).then(inline::TextMeasureCache::acquire).filter(|cache| !cache.is_nested());
        for word in shown_text(text, st).split_ascii_whitespace().flat_map(breaks::parts) {
            let w = match &mut known {
                Some(known) => {
                    let (whole, _, rest) = known.measure_fine(word, fs, custom_font_id, bold, italic);
                    whole * FINE + rest
                }
                None => measure_text_fine(word, fs, custom_font_id, bold, italic).0,
            };
            let w = whole_pixels(w + letter_spacing_fine(st.letter_spacing, word));
            if w > max_w {
                max_w = w;
            }
        }
        return max_w + extra;
    }

    if replaced && !sized {
        return natural_size(dom, node_id, images, st.generated.content_url.as_deref(), st).size.0.saturating_add(pad_border);
    }
    if replaced {
        return flex::measure_max_content(dom, styles, pseudo, node_id, images, viewport_w);
    }

    if matches!(st.display, Display::Grid | Display::InlineGrid) {
        return grid::intrinsic_width(dom, styles, pseudo, node_id, images, viewport_w, true).saturating_add(pad_border);
    }

    // A single flex line has to accommodate its in-flow items together.
    let row = matches!(st.display, Display::Flex | Display::InlineFlex)
        && matches!(
            st.flex_direction,
            crate::style::FlexDirection::Row | crate::style::FlexDirection::RowReverse
        )
        && st.flex_wrap == crate::style::FlexWrap::Nowrap;
    let mut width = 0i32;
    let mut first = true;
    // Without line breaks, neighbours on a line count together.
    let unbroken = matches!(st.white_space, crate::style::WhiteSpace::Nowrap | crate::style::WhiteSpace::Pre)
        && !matches!(st.display, Display::Flex | Display::InlineFlex);
    // The first line starts with the indent. More than one word may break.
    let mut line = if unbroken && st.text_indent != 0 && is_block_container(dom, styles, pseudo, node_id) { st.text_indent } else { 0 };
    width = width.max(markers::inside_width(dom, pseudo, node_id, st));
    for made in [&pseudo.before, &pseudo.after] {
        let least = made.get(node_id).and_then(|made| made.as_deref())
            .map_or(0, |made| block::generated_min_width(made, images, viewport_w));
        if row && least > 0 {
            width = width.saturating_add(least).saturating_add(if first { 0 } else { st.column_gap });
            first = false;
        } else {
            width = width.max(least);
        }
    }
    for &cid in pseudo.children(dom, node_id) {
        let child = &styles[cid];
        if unbroken && line > 0 && matches!(&dom.nodes[cid].node_type, NodeType::Text(t) if !t.is_empty() && t.trim().is_empty()) {
            line = line.saturating_add(flex::measure_max_content(dom, styles, pseudo, cid, images, viewport_w));
            continue;
        }
        if child.display == Display::None
            || matches!(child.position, Position::Absolute | Position::Fixed)
            || matches!(&dom.nodes[cid].node_type, NodeType::Text(t) if t.trim().is_empty())
        {
            continue;
        }
        let mut cw = measure_min_content(dom, styles, pseudo, cid, images, viewport_w);
        if row {
            cw = flex::with_basis(child, cw);
        }
        // A capped child cannot force a fit-content parent to the width of
        // its overflowing descendants. Percentage caps need a definite basis.
        let edges = if child.box_sizing == BoxSizing::BorderBox { 0 } else { inline_edges(child) };
        let cw = cw.max(if child.min_width > 0 { child.min_width + edges } else { 0 });
        let cw = if let Some(maximum) = child.max_width.filter(|&v| v >= 0) {
            cw.min(maximum.max(child.min_width).saturating_add(edges))
        } else {
            cw
        };
        if row {
            if !first {
                width = width.saturating_add(st.column_gap);
            }
            width = width.saturating_add(cw)
                .saturating_add(child.margin_left)
                .saturating_add(child.margin_right);
            first = false;
        } else if unbroken && child.float == crate::style::FloatVal::None && dom.tag(cid) != Some(Tag::Br)
            && matches!(child.display, Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
        {
            line = line.saturating_add(cw).saturating_add(child.margin_left).saturating_add(child.margin_right);
            width = width.max(line);
        } else {
            line = 0;
            let margins = if child.display == Display::Inline { 0 } else { child.margin_left + child.margin_right };
            width = width.max(cw.saturating_add(margins));
        }
    }
    if !unbroken && !matches!(st.display, Display::Flex | Display::InlineFlex) && is_block_container(dom, styles, pseudo, node_id) {
        width = width.max(joined::widest_word(dom, styles, pseudo, node_id));
    }
    width.saturating_add(pad_border)
}

pub(super) fn shrink_abs_box_to_contents(abs_box: &mut LayoutBox) {
    if abs_box.children.is_empty() {
        return;
    }

    let left_border = abs_box.border_left_width;
    let right_border = abs_box.border_right_width;
    let trailing_non_content = abs_box.padding.right + right_border;
    let horizontal_non_content =
        left_border + abs_box.padding.left + abs_box.padding.right + right_border;
    let mut max_right = horizontal_non_content;
    for child in &abs_box.children {
        if child.is_out_of_flow {
            continue;
        }
        let right_edge = child.x + child.width + child.margin.right + trailing_non_content;
        if right_edge > max_right {
            max_right = right_edge;
        }
    }
    abs_box.width = abs_box.width.min(max_right.max(horizontal_non_content));
}

pub(super) fn measure_abs_auto_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    images: &ImageCache,
    viewport_w: i32,
    max_width: i32,
) -> i32 {
    let style = &styles[node_id];
    let pad_border = inline_edges(style);

    match &dom.get(node_id).node_type {
        crate::dom::NodeType::Comment(_) => return 0,
        crate::dom::NodeType::Text(text) => {
            let measured = trim_leading_ascii_ws(text);
            if measured.trim().is_empty() {
                return pad_border.max(1);
            }
            let bold = style.font_weight.is_bold();
            let italic = matches!(style.font_style, crate::style::FontStyleVal::Italic);
            let font_id = style
                .font_family
                .as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic))
                .unwrap_or(0);
            let tw = measure_collapsed_text_width(
                measured,
                style.font_size,
                font_id,
                bold,
                italic,
                style.letter_spacing,
                style.word_spacing,
            );
            let extra = pseudo.letters.extra_width(node_id, style, images, viewport_w);
            return (tw + extra + pad_border).min(max_width).max(1);
        }
        crate::dom::NodeType::Element { .. } => {}
    }

    // An image may be known by its attributes before it has loaded.
    if dom.tag(node_id) == Some(Tag::Img) || style.generated.content_url.is_some() {
        return filled_width(dom, node_id, images, style, max_width)
            .unwrap_or_else(|| replaced_max_content(dom, styles, node_id, style, images)).min(max_width).max(1);
    }
    let content = flex::max_content_width(dom, styles, pseudo, node_id, images, viewport_w);
    // build_block takes an available width and deducts the item's own
    // margins. Include them here so a shrink-to-fit group does not lose
    // that space a second time before its children are laid out.
    let (_, right, _, left) = resolve_margins(style, max_width);
    let margins = left.saturating_add(right);
    let wanted = content.max(pad_border).saturating_add(margins);
    if wanted <= max_width {
        return wanted.max(1);
    }
    // Never narrower than the longest word (CSS 2, section 10.3.7).
    let least = measure_min_content(dom, styles, pseudo, node_id, images, viewport_w).saturating_add(margins);
    max_width.max(least).min(wanted).max(1)
}
