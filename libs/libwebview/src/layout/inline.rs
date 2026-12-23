//! Inline layout: line-breaking, word wrapping, and inline element fragments.

use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{
    resolve_inset, resolve_margins, BoxSizing, ComputedStyle, Display, OverflowVal, Position,
    PseudoStyles, TextAlignVal, TextDeco, TextTransform, VerticalAlign, Visibility, WhiteSpace,
};
use crate::ImageCache;

use super::{
    apply_text_transform, ascii_lower_str, font_size_px, image_dimensions, inherited_link,
    is_ascii_ws, is_bold, is_italic, measure_text, parse_attr_int, size_attr_width,
    textarea_should_use_single_line_search, BoxType, FormFieldKind, LayoutBox,
};

/// Keep the inline advance and the intrinsic contribution of generated
/// text in sync. Margins belong to the advance, not the painted glyph box.
fn generated_text_metrics(
    ps: &ComputedStyle,
    available: i32,
    cache: Option<&mut TextMeasureCache>,
) -> Option<(i32, i32, u32, i32, i32)> {
    let text = ps.content.as_deref()?;
    if text.is_empty() || ps.display == Display::None {
        return None;
    }
    let size = if ps.font_size > 0 { ps.font_size } else { 16 };
    let bold = is_bold(ps);
    let italic = is_italic(ps);
    let font = ps.font_family.as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, ps.font_weight.0, italic))
        .unwrap_or(0);
    let (width, height) = match cache {
        Some(cache) => cache.measure(text, size, font, bold, italic),
        None => super::measure_text(text, size, font, bold, italic),
    };
    let width = width + super::letter_spacing_extent(ps.letter_spacing, text);
    let (_, right, _, left) = resolve_margins(ps, available);
    Some((width, height, font, left, right))
}

pub(super) fn generated_text_width(ps: &ComputedStyle, available: i32, images: &ImageCache, viewport_w: i32) -> i32 {
    if super::block::is_inline_decoration(ps) {
        let (_, right, _, left) = resolve_margins(ps, available);
        return super::block::generated_outer_width(ps, available, images, viewport_w) + left + right;
    }
    if super::block::is_block_pseudo(ps) {
        return 0;
    }
    generated_text_metrics(ps, available, None)
        .map_or(0, |(w, _, _, left, right)| w + left + right)
}

/// Ends a line. The empty run keeps an empty line as high as its font.
fn forced_break(style: &ComputedStyle) -> InlineFragment {
    let mut layout_box = LayoutBox::new(None, BoxType::Inline);
    layout_box.font_size = font_size_px(style);
    layout_box.text = Some(String::new());
    InlineFragment { width: 0, height: style.line_height.max(0), layout_box, breaks_after: true }
}

fn push_generated_fragment(
    ps: &ComputedStyle,
    available: i32,
    images: &ImageCache,
    viewport_w: i32,
    cache: &mut TextMeasureCache,
    out: &mut Vec<InlineFragment>,
) {
    if super::block::is_inline_decoration(ps) {
        let width = super::block::generated_outer_width(ps, available, images, viewport_w);
        let mut icon = super::block::build_generated_item(ps, width, None, available, images, viewport_w);
        icon.box_type = BoxType::InlineBlock;
        // The text stands on a line, which gives the box its baseline.
        if let Some(mut text) = icon.children.pop() {
            let mut line = LayoutBox::new(None, BoxType::LineBox);
            (line.x, line.y, line.width, line.height) = (text.x, text.y, text.width, text.height);
            line.baseline = super::font_metrics(text.font_size, text.custom_font_id, text.bold, text.italic).1;
            (text.x, text.y) = (0, 0);
            line.children.push(text);
            icon.children.push(line);
        }
        let height = (icon.height + icon.margin.top + icon.margin.bottom).max(0);
        icon.baseline_shift = match ps.vertical_align {
            VerticalAlign::Middle => font_size_px(ps) / 4 - height / 2,
            _ => inline_shift(ps, Some(ps)),
        };
        let width = icon.width + icon.margin.left + icon.margin.right;
        icon.x = icon.margin.left;
        icon.y = icon.margin.top;
        super::apply_transform_translation(&mut icon, ps);
        out.push(InlineFragment { width, height, layout_box: icon, breaks_after: false });
        return;
    }
    let breaks = !matches!(ps.white_space, WhiteSpace::Normal | WhiteSpace::Nowrap);
    if breaks && ps.display != Display::None && ps.content.as_deref().is_some_and(|text| text.contains('\n')) {
        for (index, part) in ps.content.as_deref().unwrap_or_default().split('\n').enumerate() {
            if index > 0 {
                out.push(forced_break(ps));
            }
            // Only `pre` and `pre-wrap` keep the spaces around a break.
            let part = if ps.white_space == WhiteSpace::PreLine { part.trim_matches(' ') } else { part };
            let mut style = ps.clone();
            style.content = Some(String::from(part));
            push_generated_fragment(&style, available, images, viewport_w, cache, out);
        }
        return;
    }
    let Some((width, height, font, left, right)) =
        generated_text_metrics(ps, available, Some(cache)) else { return };
    let size = if ps.font_size > 0 { ps.font_size } else { 16 };
    let mut text = LayoutBox::new_text(
        ps.content.clone().unwrap_or_default(), size, is_bold(ps), is_italic(ps), ps.color,
    );
    text.x = left;
    text.width = width;
    text.custom_font_id = font;
    text.bg_color = ps.background_color;
    text.visibility_hidden = ps.visibility != Visibility::Visible;
    text.text_decoration = ps.text_decoration;
    text.letter_spacing = ps.letter_spacing;
    out.push(InlineFragment {
        width: width + left + right,
        height,
        layout_box: text,
        breaks_after: false,
    });
}

/// Represents a single inline fragment before line-breaking.
struct InlineFragment {
    width: i32,
    height: i32,
    layout_box: LayoutBox,
    breaks_after: bool,
}

// Page-wide measurement cache.  Shared across every inline formatting context
// in a layout pass *and* across layout passes (relayout, progressive layout,
// scroll-driven layout upgrades) so that the same word is never re-shaped twice
// while the font registry is unchanged.  Sized for a whole document rather than
// a single paragraph.  Must stay a power of two (used as a mask).
const TEXT_MEASURE_CACHE_BUCKETS: usize = 8192;
// Tolerance for greedy line breaking. Must stay small: every pixel of
// allowed overflow is drawn past the line box (there is no later
// reconciliation), so large values visibly overhang the container edge.
const INLINE_WRAP_EPSILON_PX: i32 = 2;

struct TextMeasureCacheEntry {
    text: String,
    text_hash: u64,
    font_size: i32,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    size: (i32, i32),
}

/// The outermost formatting context owns the full measurement cache.
/// Its empty placeholder identifies recursive layout (e.g. inline-block)
/// without keeping any outstanding borrow through font or layout calls.
struct PersistentMeasure {
    buckets: Vec<Option<TextMeasureCacheEntry>>,
    scratch: Vec<InlineFragment>,
    generation: u64,
}

thread_slot!(static PERSISTENT_MEASURE: PersistentMeasure);

/// The fragments of an inline element that paints a box of its own.
struct InlineBox {
    node_id: NodeId,
    /// Range of fragments, including the edges at both ends.
    start: usize,
    end: usize,
}

struct TextMeasureCache {
    /// Inline boxes of the current formatting context, outermost first.
    boxes: Vec<InlineBox>,
    /// Fragments that belong to the one after or before them.
    leading: Vec<usize>,
    trailing: Vec<usize>,
    buckets: Vec<Option<TextMeasureCacheEntry>>,
    scratch: Vec<InlineFragment>,
    generation: u64,
    nested: bool,
}

impl TextMeasureCache {
    fn acquire() -> Self {
        let generation = crate::font_generation();
        let taken = PERSISTENT_MEASURE.replace(Some(PersistentMeasure {
            generation,
            buckets: Vec::new(),
            scratch: Vec::new(),
        }));
        let nested = taken.as_ref().is_some_and(|p| p.buckets.is_empty());
        let (buckets, scratch) = match taken {
            Some(p) if p.generation == generation => (p.buckets, p.scratch),
            _ => (Vec::new(), Vec::new()),
        };
        Self {
            boxes: Vec::new(),
            leading: Vec::new(),
            trailing: Vec::new(),
            buckets,
            scratch,
            generation,
            nested,
        }
    }

    fn measure(
        &mut self,
        text: &str,
        font_size: i32,
        custom_font_id: u32,
        bold: bool,
        italic: bool,
    ) -> (i32, i32) {
        let text_hash = hash_text_measure_key(text);
        if self.buckets.is_empty() {
            // A recursive context only lives for one embedded run. Avoid
            // allocating thousands of cold slots for a single short label.
            let count = if self.nested {
                64
            } else {
                TEXT_MEASURE_CACHE_BUCKETS
            };
            self.buckets.resize_with(count, || None);
        }
        let idx = text_hash as usize & (self.buckets.len() - 1);
        if let Some(entry) = self.buckets[idx].as_ref() {
            if entry.text_hash == text_hash
                && entry.font_size == font_size
                && entry.custom_font_id == custom_font_id
                && entry.bold == bold
                && entry.italic == italic
                && entry.text == text
            {
                return entry.size;
            }
        }

        let size = measure_text(text, font_size, custom_font_id, bold, italic);
        self.buckets[idx] = Some(TextMeasureCacheEntry {
            text: String::from(text),
            text_hash,
            font_size,
            custom_font_id,
            bold,
            italic,
            size,
        });
        size
    }
}

impl Drop for TextMeasureCache {
    fn drop(&mut self) {
        if self.nested {
            return;
        }
        if self.buckets.is_empty() {
            PERSISTENT_MEASURE.replace(None);
            return;
        }
        // Check the buckets back into the persistent slot for the next inline
        // formatting context / layout pass.  Move them out so no reference into
        // the dropped cache escapes.
        let buckets = core::mem::take(&mut self.buckets);
        let generation = self.generation;
        PERSISTENT_MEASURE.replace(Some(PersistentMeasure {
            buckets,
            scratch: core::mem::take(&mut self.scratch),
            generation,
        }));
    }
}

fn hash_text_measure_key(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in text.as_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    hash ^ ((text.len() as u64) << 32)
}

fn apply_inline_control_style(bx: &mut LayoutBox, style: Option<&ComputedStyle>) {
    bx.visibility_hidden = style.is_some_and(|style| style.visibility != Visibility::Visible);
    let Some(style) = style else {
        return;
    };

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
    bx.overflow_hidden = !matches!(style.overflow_x, OverflowVal::Visible)
        || !matches!(style.overflow_y, OverflowVal::Visible);
    bx.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    bx.opacity = style.opacity;
    bx.backdrop_filter_blur = style.backdrop_filter.blur_px;
    bx.font_size = font_size_px(style);
    bx.bold = is_bold(style);
    bx.italic = is_italic(style);
    if let Some(ref family) = style.font_family {
        if let Some(wf_id) = crate::lookup_web_font_variant(family, style.font_weight.0, bx.italic) {
            bx.custom_font_id = wf_id;
        }
    }
    bx.padding = super::edges_from(
        style.padding_top,
        style.padding_right,
        style.padding_bottom,
        style.padding_left,
    );
    bx.border_width = style.border_width;
    bx.border_color = style.border_color;
    bx.border_radius = style.border_radius;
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
    bx.border_top_style = style.border_top.style;
    bx.border_right_style = style.border_right.style;
    bx.border_bottom_style = style.border_bottom.style;
    bx.border_left_style = style.border_left.style;
    bx.outline_width = style.outline_width;
    bx.outline_style = style.outline_style;
    bx.outline_color = style.outline_color;
    bx.outline_offset = style.outline_offset;
    bx.box_shadows = style.box_shadows.clone();
    bx.text_shadows = style.text_shadows.clone();
    bx.set_image_layers(style, style);
    bx.filter = style.filter.clone();
    bx.clip_path = style.clip_path.clone();
    bx.clip_rect = style.clip_rect;
    bx.letter_spacing = style.letter_spacing;
    bx.text_align = style.text_align;
}

fn inline_control_outer_size(
    style: Option<&ComputedStyle>,
    content_w: i32,
    content_h: i32,
) -> (i32, i32) {
    let Some(style) = style else {
        return (content_w.max(1), content_h.max(1));
    };
    if style.box_sizing == BoxSizing::BorderBox {
        return (content_w.max(1), content_h.max(1));
    }
    let border_w = style.border_left.width
        + style.border_right.width
        + style.padding_left
        + style.padding_right;
    let border_h = style.border_top.width
        + style.border_bottom.width
        + style.padding_top
        + style.padding_bottom;
    ((content_w + border_w).max(1), (content_h + border_h).max(1))
}

fn resolve_inline_control_width(
    style: Option<&ComputedStyle>,
    available_width: i32,
    fallback: i32,
) -> i32 {
    let Some(style) = style else {
        return fallback.max(1);
    };
    if let Some(w) = style.width {
        return w.max(1);
    }
    if let Some(pct) = style.width_pct {
        return ((available_width.max(0) as i64 * pct as i64) / 10000).max(1) as i32;
    }
    if let Some((px100, pct100)) = style.width_calc {
        return (px100 / 100 + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32)
            .max(1);
    }
    fallback.max(1)
}

fn resolve_inline_control_height(style: Option<&ComputedStyle>, fallback: i32) -> i32 {
    let Some(style) = style else {
        return fallback.max(1);
    };
    if let Some(h) = style.height {
        return h.max(1);
    }
    if let Some((px100, _pct100)) = style.height_calc {
        return (px100 / 100).max(1);
    }
    fallback.max(1)
}

fn inline_box_has_visuals(style: &ComputedStyle) -> bool {
    style.background_color != 0
        || style.background_color_is_current
        || style.padding_left != 0
        || style.padding_right != 0
        || style.padding_top != 0
        || style.padding_bottom != 0
        || style.border_top.width > 0
        || style.border_right.width > 0
        || style.border_bottom.width > 0
        || style.border_left.width > 0
}

fn build_empty_inline_visual_box(node_id: NodeId, style: &ComputedStyle) -> LayoutBox {
    let mut bx = LayoutBox::new(Some(node_id), BoxType::Inline);
    bx.is_positioned = style.position != Position::Static;
    bx.visibility_hidden = matches!(style.visibility, Visibility::Hidden | Visibility::Collapse);
    bx.overflow_hidden = !matches!(style.overflow_x, OverflowVal::Visible)
        || !matches!(style.overflow_y, OverflowVal::Visible);
    bx.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    bx.opacity = style.opacity;
    bx.backdrop_filter_blur = style.backdrop_filter.blur_px;
    bx.color = style.color;
    bx.bg_color = if style.background_color_is_current {
        style.color
    } else {
        style.background_color
    };
    bx.font_size = font_size_px(style);
    bx.bold = is_bold(style);
    bx.italic = is_italic(style);
    bx.text_decoration = style.text_decoration;
    bx.padding.left = style.padding_left.max(0);
    bx.padding.right = style.padding_right.max(0);
    bx.padding.top = style.padding_top.max(0);
    bx.padding.bottom = style.padding_bottom.max(0);
    bx.border_width = style.border_width;
    bx.border_color = style.border_color;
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
    bx.border_top_left_radius = style.border_top_left_radius;
    bx.border_top_right_radius = style.border_top_right_radius;
    bx.border_bottom_right_radius = style.border_bottom_right_radius;
    bx.border_bottom_left_radius = style.border_bottom_left_radius;
    bx.outline_width = style.outline_width;
    bx.outline_style = style.outline_style;
    bx.outline_color = style.outline_color;
    bx.outline_offset = style.outline_offset;
    bx.box_shadows = style.box_shadows.clone();
    bx.text_shadows = style.text_shadows.clone();
    bx.set_image_layers(style, style);
    bx.filter = style.filter.clone();
    bx.clip_path = style.clip_path.clone();
    bx.clip_rect = style.clip_rect;
    if let Some(ref family) = style.font_family {
        if let Some(wf_id) = crate::lookup_web_font_variant(family, style.font_weight.0, bx.italic) {
            bx.custom_font_id = wf_id;
        }
    }
    bx
}

fn inline_replaced_fragment_metrics(bx: &LayoutBox) -> (i32, i32) {
    (
        (bx.margin.left + bx.width + bx.margin.right).max(0),
        (bx.margin.top + bx.height + bx.margin.bottom).max(0),
    )
}

/// The invisible text every line starts with: font and `line-height` of the
/// block (CSS Inline Layout 3, section 5.4.1).
struct Strut {
    font_size: i32,
    ascent: i32,
    descent: i32,
    /// Extent of the line above and below the baseline.
    above: i32,
    below: i32,
}

impl Strut {
    fn new(style: Option<&ComputedStyle>, line_height: i32) -> Self {
        let (font_size, height, ascent) = style.map_or((16, 19, 15), |style| {
            let (bold, italic) = (is_bold(style), is_italic(style));
            let font = style.font_family.as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, style.font_weight.0, italic))
                .unwrap_or(0);
            let size = font_size_px(style);
            let (height, ascent) = super::font_metrics(size, font, bold, italic);
            (size, height, ascent)
        });
        let above = ascent + (line_height - height).div_euclid(2);
        Self { font_size, ascent, descent: height - ascent, above, below: line_height - above }
    }
}

/// How far `vertical-align` raises an inline element above its parent.
fn inline_shift(style: &ComputedStyle, parent: Option<&ComputedStyle>) -> i32 {
    let size = parent.map_or(16, font_size_px);
    match style.vertical_align {
        VerticalAlign::Sub => -(size / 5),
        VerticalAlign::Super => size / 3,
        VerticalAlign::Length(offset) => offset,
        // The middle of the box moves to half the x-height of the parent.
        VerticalAlign::Middle => size / 4 - font_size_px(style) * 3 / 10,
        _ => 0,
    }
}

/// Baseline of the first line in a block, from its top border edge.
pub(super) fn first_baseline(bx: &LayoutBox) -> Option<i32> {
    bx.children.iter().filter(|child| !child.is_out_of_flow).find_map(|child| {
        if matches!(child.box_type, BoxType::LineBox) {
            return (child.height > 0).then_some(child.y + child.baseline);
        }
        first_baseline(child).map(|baseline| child.y + baseline)
    })
}

/// Baseline of the last line in a block, from its top border edge.
fn last_baseline(bx: &LayoutBox) -> Option<i32> {
    bx.children.iter().rev().filter(|child| !child.is_out_of_flow).find_map(|child| {
        if matches!(child.box_type, BoxType::LineBox) {
            return (child.height > 0).then_some(child.y + child.baseline);
        }
        last_baseline(child).map(|baseline| child.y + baseline)
    })
}

/// Set the height of a line and the vertical position of its fragments.
/// `advances` has the height that each fragment takes in the line.
fn finish_line(line: &mut LayoutBox, advances: &mut Vec<i32>, line_h: i32, strut: &Strut, styles: &[ComputedStyle]) {
    trim_trailing_collapsible_spaces(line);
    // Lines consisting entirely of zero-height content, such as collapsed
    // overflow:hidden blocks, stay empty.
    if line_h <= 0 {
        for child in &mut line.children {
            child.y -= inline_baseline_height(child);
        }
        line.height = 0;
        advances.clear();
        return;
    }
    let mut above = strut.above;
    let mut below = strut.below;
    // Extent above the baseline; None aligns with an edge of the line.
    let mut places: Vec<Option<i32>> = Vec::with_capacity(line.children.len());
    let mut edges = 0;
    for (child, &advance) in line.children.iter().zip(advances.iter()) {
        let atomic = child.text.is_none() || child.form_field.is_some();
        let align = child.node_id.filter(|_| atomic).and_then(|id| styles.get(id)).map(|style| style.vertical_align);
        let up = if !atomic {
            let (height, ascent) =
                super::font_metrics(child.font_size, child.custom_font_id, child.bold, child.italic);
            ascent + (advance - height).div_euclid(2)
        } else {
            let own = match align {
                Some(VerticalAlign::Top | VerticalAlign::Bottom) => {
                    edges = edges.max(advance);
                    places.push(None);
                    continue;
                }
                Some(VerticalAlign::Middle) => advance / 2 + strut.font_size / 4,
                Some(VerticalAlign::TextTop) => strut.ascent,
                Some(VerticalAlign::TextBottom) => advance - strut.descent,
                align => {
                    let baseline = if matches!(child.box_type, BoxType::InlineBlock) && !child.overflow_hidden {
                        last_baseline(child).map(|baseline| child.margin.top + baseline)
                    } else {
                        control_baseline(child)
                    };
                    baseline.unwrap_or(advance) + match align {
                        Some(VerticalAlign::Sub) => -(strut.font_size / 5),
                        Some(VerticalAlign::Super) => strut.font_size / 3,
                        Some(VerticalAlign::Length(offset)) => offset,
                        _ => 0,
                    }
                }
            };
            own
        } + child.baseline_shift;
        if advance > 0 && !child.is_out_of_flow {
            above = above.max(up);
            below = below.max(advance - up);
        }
        places.push(Some(up));
    }
    below = below.max(edges - above);
    let height = (above + below).max(0);
    for ((child, &advance), place) in line.children.iter_mut().zip(advances.iter()).zip(places) {
        if child.text.is_some() && child.form_field.is_none() {
            let (font_height, _) =
                super::font_metrics(child.font_size, child.custom_font_id, child.bold, child.italic);
            child.y += above - place.unwrap_or(0) + (advance - font_height).div_euclid(2);
            continue;
        }
        child.y += match place {
            Some(up) => above - up,
            None if child.node_id.and_then(|id| styles.get(id))
                .is_some_and(|style| matches!(style.vertical_align, VerticalAlign::Bottom)) => height - advance,
            None => 0,
        };
    }
    line.height = height;
    line.baseline = above;
    advances.clear();
}

/// Single-line controls line up with the text they show.
fn control_baseline(bx: &LayoutBox) -> Option<i32> {
    use FormFieldKind::*;
    match bx.form_field {
        Some(TextInput | Password | Submit | ButtonEl) => {
            let (height, ascent) = super::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
            Some(bx.margin.top + (bx.height - height) / 2 + ascent)
        }
        _ => None,
    }
}

fn inline_baseline_height(bx: &LayoutBox) -> i32 {
    if bx.image_src.is_some() || bx.form_field.is_some() {
        return (bx.margin.top + bx.height + bx.margin.bottom).max(0);
    }
    bx.height.max(0)
}

/// Lay out a run of inline child nodes, performing word wrapping.
/// Returns a list of line boxes positioned at x = `start_x`.
pub fn layout_inline_content(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    available_width: i32,
    start_x: i32,
    images: &ImageCache,
    text_align: TextAlignVal,
    line_height: i32,
    viewport_w: i32,
) -> Vec<LayoutBox> {
    layout_inline_content_with_pseudo(
        dom,
        styles,
        pseudo,
        child_ids,
        available_width,
        start_x,
        images,
        text_align,
        line_height,
        viewport_w,
        0,
        None,
        None,
    )
}

/// Like `layout_inline_content` but also accepts inline before/after pseudo-element styles
/// from the block parent (these are not reachable through child_ids).
pub fn layout_inline_content_with_pseudo(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    child_ids: &[NodeId],
    available_width: i32,
    start_x: i32,
    images: &ImageCache,
    text_align: TextAlignVal,
    line_height: i32,
    viewport_w: i32,
    parent_height: i32,
    before_ps: Option<&ComputedStyle>,
    after_ps: Option<&ComputedStyle>,
) -> Vec<LayoutBox> {
    // Determine text_indent from the parent style of the first child.
    let text_indent = if let Some(&first_cid) = child_ids.first() {
        let dom_node = dom.get(first_cid);
        if let Some(pid) = dom_node.parent {
            styles[pid].text_indent
        } else {
            0
        }
    } else {
        0
    };

    // 1. Flatten all inline children into fragments.
    let mut text_measure_cache = TextMeasureCache::acquire();
    let mut fragments = core::mem::take(&mut text_measure_cache.scratch);

    if let Some(ps) = before_ps {
        push_generated_fragment(ps, available_width, images, viewport_w, &mut text_measure_cache, &mut fragments);
    }

    for &cid in child_ids {
        let style = &styles[cid];
        if style.display == Display::None {
            continue;
        }
        collect_inline_fragments(
            dom,
            styles,
            pseudo,
            cid,
            &mut fragments,
            &mut text_measure_cache,
            available_width,
            images,
            0,
            viewport_w,
            parent_height,
        );
    }

    if let Some(ps) = after_ps {
        push_generated_fragment(ps, available_width, images, viewport_w, &mut text_measure_cache, &mut fragments);
    }

    // 2. Break fragments into lines.
    let mut lines: Vec<LayoutBox> = Vec::new();
    let mut line = LayoutBox::new(None, BoxType::LineBox);
    line.x = start_x;
    line.width = available_width;
    let strut = Strut::new(
        child_ids.first().and_then(|&id| dom.get(id).parent).and_then(|id| styles.get(id)).or(before_ps).or(after_ps),
        line_height,
    );
    let mut advances: Vec<i32> = Vec::new();
    // Apply text-indent to the first line
    let mut line_x = text_indent;
    let mut line_h: i32 = 0;
    let first_line_width = available_width - line_x;

    // Most labels fit on a single line. Avoid geometric growth and repeated
    // relocation of large LayoutBox values for those short runs.
    if fragments.len() <= 16
        && fragments
            .iter()
            .all(|f| !f.breaks_after && !f.layout_box.is_out_of_flow)
        && fragments.iter().map(|f| f.width as i64).sum::<i64>() <= first_line_width as i64
    {
        line.children.reserve_exact(fragments.len());
    }
    let boxes = core::mem::take(&mut text_measure_cache.boxes);
    let leading = core::mem::take(&mut text_measure_cache.leading);
    let trailing = core::mem::take(&mut text_measure_cache.trailing);
    // Which fragment each child of a line came from.
    let mut origins: Vec<Vec<usize>> = Vec::new();
    let mut origin: Vec<usize> = Vec::new();
    let mut starts: Vec<i32> = Vec::new();
    let can_break = break_opportunities(&fragments, &leading, &trailing, styles);
    for (frag_index, frag) in fragments.drain(..).enumerate() {
        let fw = frag.width;
        let fh = frag.height;
        let is_collapsible_space = matches!(frag.layout_box.text.as_deref(), Some(" "));
        let _cur_avail = if lines.is_empty() {
            first_line_width
        } else {
            available_width
        };

        // CSS 2.1 §9.2.1.1: a block nested in an inline splits the run
        // even if its specified width fits beside the preceding content.
        let interrupts_flow =
            frag.breaks_after && matches!(frag.layout_box.box_type, BoxType::InlineBlock);
        if interrupts_flow && !line.children.is_empty() {
            finish_line(&mut line, &mut advances, line_h, &strut, styles);
            origins.push(core::mem::take(&mut origin));
            starts.clear();
            lines.push(line);
            line = LayoutBox::new(None, BoxType::LineBox);
            line.x = start_x;
            line.width = available_width;
            line_x = 0;
            line_h = 0;
        }

        if interrupts_flow {
            // Keep the margin box advance separate from the border box.
            // Neither line-height nor text/vertical alignment applies here.
            let mut wrapper = LayoutBox::new(None, BoxType::Block);
            wrapper.x = start_x;
            wrapper.width = available_width;
            wrapper.height = fh;
            wrapper.children.push(frag.layout_box);
            lines.push(wrapper);
            origins.push(Vec::new());
            line_x = 0;
            continue;
        }

        // Collapsed whitespace must not generate visible advance at the start
        // of a line. This keeps line layout aligned with CSS whitespace
        // collapsing and prevents shrink-to-fit width mismatches.
        if is_collapsible_space
            && line.children.iter().rev().find(|child| !child.is_out_of_flow)
                .is_none_or(|child| child.text.as_deref() == Some(" "))
        {
            continue;
        }

        // Check if we need to wrap. The line ends at the last opportunity
        // before the overflow; without one it stays as long as it is.
        if line_x > 0
            && line_x + fw > available_width + INLINE_WRAP_EPSILON_PX
            && !line.children.is_empty()
            // A forced break ends the line it stands on, however long.
            && !(frag.breaks_after && fw == 0)
        {
            let keep = if can_break[frag_index] {
                Some(origin.len())
            } else {
                (1..origin.len()).rev().find(|&at| can_break[origin[at]])
            };
            if let Some(keep) = keep {
                let moved: Vec<LayoutBox> = line.children.drain(keep..).collect();
                let moved_origin = origin.split_off(keep);
                let moved_starts = starts.split_off(keep);
                let mut moved_advances = advances.split_off(keep);
                let height = |boxes: &[LayoutBox], advances: &[i32]| {
                    boxes.iter().zip(advances)
                        .filter(|(child, _)| child.text.as_deref() != Some(" ") && !child.is_out_of_flow)
                        .map(|(_, &advance)| advance).max().unwrap_or(0)
                };
                if !moved.is_empty() {
                    line_h = height(&line.children, &advances);
                }
                finish_line(&mut line, &mut advances, line_h, &strut, styles);
                lines.push(line);
                origins.push(core::mem::replace(&mut origin, moved_origin));
                line = LayoutBox::new(None, BoxType::LineBox);
                line.x = start_x;
                line.width = available_width;
                line_h = height(&moved, &moved_advances);
                // No text-indent on subsequent lines
                let shift = moved_starts.first().copied().unwrap_or(line_x);
                line_x -= shift;
                starts.clear();
                starts.extend(moved_starts.iter().map(|x| x - shift));
                advances.append(&mut moved_advances);
                for mut child in moved {
                    child.x -= shift;
                    line.children.push(child);
                }
            }
        }

        // If the current fragment was the break opportunity itself, the wrap
        // above can move a collapsible space to the beginning of the next line.
        // CSS whitespace collapsing discards that leading space.
        if is_collapsible_space && line.children.is_empty() {
            continue;
        }

        let mut child = frag.layout_box;
        // line.x already contains the parent's padding, border and floats.
        // Each fragment is positioned relative to that line.
        child.x += line_x;
        if !child.is_out_of_flow {
            if child.width <= 0 {
                child.width = fw;
            }
            if child.height <= 0 {
                child.height = fh;
            }
        }
        if child.is_out_of_flow {
            child.static_position_x = Some(child.x);
            child.static_position_y = Some(child.y);
        }

        starts.push(line_x);
        line_x += fw;
        // Trailing collapsed whitespace must not raise the line height.
        // Track the CSS advance here while the fragment still carries it.
        if !is_collapsible_space && !child.is_out_of_flow {
            line_h = line_h.max(fh);
        }

        line.children.push(child);
        origin.push(frag_index);
        advances.push(fh);

        if frag.breaks_after {
            // Use line_h when > 0; do NOT apply a minimum height for lines that
            // consist entirely of zero-height content (e.g. a collapsed
            // overflow:hidden block).  Applying line_height.max(16) here would
            // give phantom height to every collapsed dropdown in the page.
            finish_line(&mut line, &mut advances, line_h, &strut, styles);
            lines.push(line);
            origins.push(core::mem::take(&mut origin));
            starts.clear();
            line = LayoutBox::new(None, BoxType::LineBox);
            line.x = start_x;
            line.width = available_width;
            line_x = 0;
            line_h = 0;
        }
    }

    // Return only empty, bounded scratch storage to this thread. Nested
    // formatting contexts own separate vectors and cannot alias this one.
    if fragments.capacity() * core::mem::size_of::<InlineFragment>() <= 64 * 1024 {
        text_measure_cache.scratch = fragments;
    }

    // Flush last line.
    if !line.children.is_empty() {
        // Same rule as in breaks_after: zero-height-only content produces a 0-height
        // line box (e.g. a trailing whitespace-only text node inside an inline element).
        finish_line(&mut line, &mut advances, line_h, &strut, styles);
        lines.push(line);
        origins.push(origin);
    }

    let ellipsis = child_ids.first()
        .and_then(|&id| dom.get(id).parent)
        .and_then(|id| styles.get(id))
        .is_some_and(|style| style.text_overflow == crate::style::TextOverflowVal::Ellipsis
            && !matches!(style.overflow_x, OverflowVal::Visible)
            && matches!(style.display, Display::Block | Display::InlineBlock | Display::FlowRoot
                | Display::ListItem | Display::TableCell));
    if ellipsis {
        for line in lines.iter_mut().filter(|line| matches!(line.box_type, BoxType::LineBox)) {
            if line.children.iter().any(|child| !child.is_out_of_flow
                && child.x + child.width > available_width + INLINE_WRAP_EPSILON_PX)
            {
                ellipsize_line(line, available_width, &mut text_measure_cache);
            }
        }
    }

    // Clamp before alignment and flex measurement, so hidden lines do not
    // displace centered labels or leave interactive fragments behind.
    if let Some(limit) = child_ids.first()
        .and_then(|&id| dom.get(id).parent)
        .and_then(|p| styles.get(p))
        .filter(|s| !s.legacy_clamp || (s.legacy_box && s.legacy_vertical))
        .and_then(|s| s.line_clamp)
    {
        if lines.len() > limit && lines.iter().all(|l| matches!(l.box_type, BoxType::LineBox)) {
            lines.truncate(limit);
            if let Some(last) = lines.last_mut() {
                ellipsize_line(last, available_width, &mut text_measure_cache);
            }
        }
    }

    // 3. Apply text-align: shift children within each line box.
    let line_count = lines.len();
    if text_align != TextAlignVal::Left {
        for (line_idx, ln) in lines.iter_mut().enumerate() {
            if !matches!(ln.box_type, BoxType::LineBox) {
                continue;
            }
            // Calculate used width of content in this line.
            let used = ln.children.last().map(|c| c.x + c.width + c.margin.right).unwrap_or(0);
            let free = available_width - used;
            if free > 0 {
                match text_align {
                    TextAlignVal::Justify => {
                        // Justify: distribute extra space between words.
                        // Don't justify the last line.
                        if line_idx < line_count - 1 && ln.children.len() > 1 {
                            let gaps = (ln.children.len() - 1) as i32;
                            if gaps > 0 {
                                let extra_per_gap = free / gaps;
                                let mut remainder = free % gaps;
                                let mut cumulative = 0i32;
                                for (ci, child) in ln.children.iter_mut().enumerate() {
                                    if ci > 0 {
                                        cumulative += extra_per_gap;
                                        if remainder > 0 {
                                            cumulative += 1;
                                            remainder -= 1;
                                        }
                                    }
                                    child.x += cumulative;
                                }
                            }
                        }
                    }
                    _ => {
                        let shift = match text_align {
                            TextAlignVal::Center => free / 2,
                            TextAlignVal::Right => free,
                            _ => 0,
                        };
                        if shift > 0 {
                            for child in &mut ln.children {
                                child.x += shift;
                            }
                        }
                    }
                }
            }
        }
    }

    annotate_text_clip_gradient_runs(&mut lines);
    place_below_text(&mut lines, styles);
    if !boxes.is_empty() {
        anchor_positioned(&mut lines, &origins, &boxes, styles, pseudo);
        for (line, origin) in lines.iter_mut().zip(&origins) {
            insert_inline_boxes(line, origin, &boxes, styles);
        }
    }

    lines
}

/// Backgrounds clipped to the text stay with the text.
fn paints_inline_box(style: &ComputedStyle) -> bool {
    style.background_clip != crate::style::BackgroundClipVal::Text
        && (style.background_color != 0
            || style.background_color_is_current
            || style.has_images()
            || !style.box_shadows.is_empty()
            || (style.outline_width > 0 && style.outline_style != crate::style::BorderStyleVal::None)
            || [&style.border_top, &style.border_right, &style.border_bottom, &style.border_left]
                .iter().any(|side| side.width > 0))
}

/// The border box of an inline element on one line, and whether it begins
/// and ends there.
fn inline_part(
    line: &LayoutBox,
    origin: &[usize],
    inline_box: &InlineBox,
    style: &ComputedStyle,
) -> Option<(LayoutBox, bool, bool)> {
    let mut span: Option<(i32, i32)> = None;
    // Top of the content area: from text of the element, or else from
    // the text around it.
    let (mut top, mut other) = (None, None);
    let size = font_size_px(style);
    let mut bx = build_empty_inline_visual_box(inline_box.node_id, style);
    let (height, ascent) = super::font_metrics(size, bx.custom_font_id, bx.bold, bx.italic);
    let (mut first, mut last) = (false, false);
    for (child, &index) in line.children.iter().zip(origin) {
        let inside = (inline_box.start..inline_box.end).contains(&index);
        first |= index == inline_box.start;
        last |= index + 1 == inline_box.end;
        if child.is_out_of_flow {
            continue;
        }
        let text = child.text.is_some() && child.form_field.is_none();
        if text && other.is_none() {
            other = Some(child.y + super::font_metrics(
                child.font_size, child.custom_font_id, child.bold, child.italic,
            ).1 - ascent);
        }
        if !inside {
            continue;
        }
        let right = child.x + child.width + child.margin.right.max(0);
        let left = if matches!(child.box_type, BoxType::InlineBlock) { child.x - child.margin.left } else { child.x };
        span = Some(span.map_or((left, right), |(a, b)| (a.min(left), b.max(right))));
        if text && child.font_size == size && top.is_none() {
            top = Some(child.y);
        }
    }
    let Some((left, right)) = span else { return None };
    let top = top.or(other).unwrap_or(line.baseline - ascent);
    bx.x = left;
    bx.width = (right - left).max(0);
    bx.y = top - bx.padding.top - bx.border_top_width;
    bx.height = height + bx.padding.top + bx.padding.bottom + bx.border_top_width + bx.border_bottom_width;
    Some((bx, first, last))
}

/// A positioned block would start below the text that comes before it.
fn place_below_text(lines: &mut [LayoutBox], styles: &[ComputedStyle]) {
    for line in lines {
        let height = line.height;
        let mut text = false;
        for child in &mut line.children {
            if !child.is_out_of_flow {
                text |= child.width > 0;
                continue;
            }
            let block = child.node_id.is_some_and(|id| !matches!(
                styles[id].display,
                Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid
            ));
            if block {
                child.static_position_x = Some(0);
                if text {
                    child.static_position_y = Some(height);
                }
            }
        }
    }
}

fn has_positioned_pseudo(pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    [&pseudo.before, &pseudo.after].iter().any(|styles| {
        styles.get(node_id).and_then(Option::as_deref).is_some_and(super::block::is_positioned_pseudo)
    })
}

/// Positioned descendants of an inline element refer to its first and last
/// box (CSS 2, section 10.1). Gather them in a box of that extent.
fn anchor_positioned(
    lines: &mut [LayoutBox],
    origins: &[Vec<usize>],
    boxes: &[InlineBox],
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
) {
    // Innermost first: what an inner element holds no longer moves.
    for inline_box in boxes.iter().rev() {
        let style = &styles[inline_box.node_id];
        let positioned = style.position != Position::Static;
        let range = inline_box.start..inline_box.end;
        let held = |child: &LayoutBox, index: &usize| child.is_out_of_flow && !child.is_fixed
            && child.node_id.is_some() && range.contains(index);
        let holds = positioned && lines.iter().zip(origins)
            .any(|(line, origin)| line.children.iter().zip(origin).any(|(child, index)| held(child, index)));
        if !holds && !has_positioned_pseudo(pseudo, inline_box.node_id) {
            continue;
        }
        let mut anchor: Option<(usize, LayoutBox)> = None;
        // Distance of each line from the first one of the element.
        let mut down = 0;
        for index in 0..lines.len().min(origins.len()) {
            if let Some((part, _, _)) = inline_part(&lines[index], &origins[index], inline_box, style) {
                match &mut anchor {
                    None => {
                        let mut bx = LayoutBox::new(Some(inline_box.node_id), BoxType::Inline);
                        (bx.x, bx.y, bx.width, bx.height) = (part.x, part.y, part.width, part.height);
                        bx.padding = part.padding;
                        bx.border_left_width = part.border_left_width;
                        bx.border_right_width = part.border_right_width;
                        bx.border_top_width = part.border_top_width;
                        bx.border_bottom_width = part.border_bottom_width;
                        bx.is_positioned = positioned;
                        bx.inline_role = super::InlineRole::Anchor;
                        anchor = Some((index, bx));
                    }
                    Some((_, bx)) => {
                        bx.width = (part.x + part.width - bx.x).max(0);
                        bx.height = down + part.y + part.height - bx.y;
                    }
                }
            }
            if anchor.is_some() {
                down += lines[index].height;
            }
        }
        let Some((first, mut anchor)) = anchor else { continue };
        if positioned {
            let mut down = 0;
            for (line, origin) in lines.iter_mut().zip(origins).skip(first) {
                for (child, index) in line.children.iter_mut().zip(origin) {
                    if !held(child, index) {
                        continue;
                    }
                    // An empty box keeps the places of the others.
                    let mut empty = LayoutBox::new(None, BoxType::Inline);
                    empty.is_out_of_flow = true;
                    let mut child = core::mem::replace(child, empty);
                    let (dx, dy) = (-anchor.x, down - anchor.y);
                    child.x += dx;
                    child.y += dy;
                    child.static_position_x = child.static_position_x.map(|x| x + dx);
                    child.static_position_y = child.static_position_y.map(|y| y + dy);
                    anchor.children.push(child);
                }
                down += line.height;
            }
        }
        lines[first].children.push(anchor);
    }
}

/// Put the part of each inline box that lies on this line behind its content.
/// Vertical padding and borders do not change the line (CSS 2.1, 10.6.1).
fn insert_inline_boxes(line: &mut LayoutBox, origin: &[usize], boxes: &[InlineBox], styles: &[ComputedStyle]) {
    let mut made: Vec<LayoutBox> = Vec::new();
    for inline_box in boxes {
        let style = &styles[inline_box.node_id];
        if !paints_inline_box(style) {
            continue;
        }
        let Some((mut bx, first, last)) = inline_part(line, origin, inline_box, style) else { continue };
        if !first {
            (bx.border_left_width, bx.padding.left) = (0, 0);
            (bx.border_top_left_radius, bx.border_bottom_left_radius) = (0, 0);
        }
        if !last {
            (bx.border_right_width, bx.padding.right) = (0, 0);
            (bx.border_top_right_radius, bx.border_bottom_right_radius) = (0, 0);
        }
        bx.text_shadows.clear();
        bx.inline_role = super::InlineRole::Part;
        made.push(bx);
    }
    if !made.is_empty() {
        line.children.splice(0..0, made);
    }
}

/// Whether a line may end before each fragment (CSS Text 3, section 5).
fn break_opportunities(
    fragments: &[InlineFragment],
    leading: &[usize],
    trailing: &[usize],
    styles: &[ComputedStyle],
) -> Vec<bool> {
    let wraps = |fragment: &InlineFragment| {
        let bx = &fragment.layout_box;
        bx.text_node.and_then(|id| styles.get(id)).is_none_or(|style|
            !matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre))
    };
    let ideograph = |c: char| (c as u32) >= 0x2e80;
    let mut out = alloc::vec![false; fragments.len()];
    let mut before: Option<&InlineFragment> = None;
    // The edges at the start of an element belong to its content.
    let mut edge = None;
    for (index, fragment) in fragments.iter().enumerate() {
        if trailing.binary_search(&index).is_ok() || fragment.layout_box.is_out_of_flow {
            continue;
        }
        if leading.binary_search(&index).is_ok() {
            edge.get_or_insert(index);
            continue;
        }
        let allowed = before.is_some_and(|before| {
            let (a, b) = (&before.layout_box, &fragment.layout_box);
            match (a.text.as_deref(), b.text.as_deref()) {
                (Some(left), Some(right)) => {
                    let (Some(last), Some(first)) = (left.chars().next_back(), right.chars().next()) else {
                        return true;
                    };
                    let space = |c: char| c.is_ascii_whitespace();
                    if space(first) {
                        wraps(fragment)
                    } else if a.text_node == b.text_node || space(last) || last == '-' {
                        wraps(before)
                    } else {
                        (ideograph(last) || ideograph(first)) && wraps(before) && wraps(fragment)
                    }
                }
                // Next to a box the text around it decides.
                (Some(_), None) => wraps(before),
                (None, Some(_)) => wraps(fragment),
                (None, None) => true,
            }
        });
        out[edge.take().unwrap_or(index)] = allowed;
        before = (!fragment.breaks_after).then_some(fragment);
    }
    out
}

fn ellipsize_line(line: &mut LayoutBox, width: i32, cache: &mut TextMeasureCache) {
    trim_trailing_collapsible_spaces(line);
    while let Some(run) = line.children.last_mut() {
        let edge = run.node_id.is_none() && run.text.is_none() && run.children.is_empty();
        let overflows = run.x + run.width > width;
        let Some(text) = &mut run.text else {
            // Edges of inline elements and boxes past the end disappear.
            if edge || overflows {
                line.children.pop();
                continue;
            }
            break;
        };
        let available = width.saturating_sub(run.x);
        let mut measure = |s: &str| cache.measure(s, run.font_size, run.custom_font_id,
            run.bold, run.italic).0;
        let mark = measure("…");
        if mark > available {
            line.children.pop();
            trim_trailing_collapsible_spaces(line);
            continue;
        }
        // Binary search UTF-8 boundaries, including for a single long word.
        let s = text.trim_end();
        let mut left = 0;
        let mut right = s.len();
        while left < right {
            let mut end = left + (right - left).div_ceil(2);
            while !s.is_char_boundary(end) { end += 1; }
            if measure(&s[..end]) + mark <= available {
                left = end;
            } else {
                right = end - 1;
                while !s.is_char_boundary(right) { right -= 1; }
            }
        }
        text.truncate(left);
        text.push('…');
        run.width = measure(text);
        break;
    }
}

fn is_text_clip_linear_gradient(bx: &LayoutBox) -> bool {
    bx.text.is_some()
        && matches!(bx.background_clip, crate::style::BackgroundClipVal::Text)
        && matches!(
            bx.background_image,
            crate::style::BackgroundImageVal::Gradient(_)
        )
}

fn annotate_text_clip_gradient_runs(lines: &mut [LayoutBox]) {
    for line in lines {
        let mut i = 0usize;
        while i < line.children.len() {
            if !is_text_clip_linear_gradient(&line.children[i]) {
                i += 1;
                continue;
            }

            let bg = line.children[i].background_image.clone();
            let mut min_x = line.children[i].x;
            let mut max_x = line.children[i].x + line.children[i].width;
            let mut end = i + 1;

            while end < line.children.len()
                && is_text_clip_linear_gradient(&line.children[end])
                && line.children[end].background_image == bg
            {
                min_x = min_x.min(line.children[end].x);
                max_x = max_x.max(line.children[end].x + line.children[end].width);
                end += 1;
            }

            let run_width = (max_x - min_x).max(1);
            for child in &mut line.children[i..end] {
                child.text_clip_origin_x = min_x;
                child.text_clip_width = run_width;
            }

            i = end;
        }
    }
}

/// Recursively collect inline fragments from a node and its inline children.
fn collect_inline_fragments(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    node_id: NodeId,
    out: &mut Vec<InlineFragment>,
    text_measure_cache: &mut TextMeasureCache,
    available_width: i32,
    images: &ImageCache,
    inherited_bg: u32,
    viewport_w: i32,
    parent_height: i32,
) {
    let node = dom.get(node_id);
    let style = &styles[node_id];

    if matches!(style.position, Position::Absolute | Position::Fixed) {
        // Positioned boxes are blocks whatever their display (CSS 2, 9.7).
        let anchored = |a: Option<i32>, b: Option<(i32, i32)>| a.is_some() || b.is_some();
        let stretched = anchored(style.left_offset, style.left_calc) && anchored(style.right_offset, style.right_calc);
        let auto = style.width.is_none() && style.width_pct.is_none() && style.width_calc.is_none();
        let shrink = auto && !stretched;
        let width = if shrink {
            super::measure_abs_auto_width(dom, styles, pseudo, node_id, images, viewport_w, available_width)
        } else {
            available_width
        };
        let mut oof_box = super::block::build_block(dom, styles, pseudo, node_id, width, images, viewport_w, 0);
        if shrink {
            super::shrink_abs_box_to_contents(&mut oof_box);
        }
        oof_box.is_out_of_flow = true;
        oof_box.is_fixed = style.position == Position::Fixed;
        oof_box.is_positioned = true;
        out.push(InlineFragment {
            width: 0,
            height: 0,
            layout_box: oof_box,
            breaks_after: false,
        });
        return;
    }

    match &node.node_type {
        NodeType::Comment(_) => return,
        NodeType::Text(text) => {
            // SVG raw text children must never be rendered as visible text.
            // The HTML parser stores the SVG inner markup (<path>, <circle>, etc.)
            // as a Text node child of the <svg> element.  Walk the full ancestor
            // chain because SVG elements like <g>, <defs> etc. become Tag::Unknown
            // and wrap the actual text nodes.
            if super::is_inside_svg(dom, node_id) {
                return;
            }

            let fs = font_size_px(style);
            let bold = is_bold(style);
            let italic = is_italic(style);
            let color = style.color;
            let link = inherited_link(dom, node_id);
            let deco = style.text_decoration;

            // Apply text-transform
            let transformed = if style.text_transform != TextTransform::None {
                alloc::borrow::Cow::Owned(apply_text_transform(text, style.text_transform))
            } else {
                alloc::borrow::Cow::Borrowed(text.as_str())
            };

            let custom_font_id = style
                .font_family
                .as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, style.font_weight.0, italic))
                .unwrap_or(0);
            let start_idx = out.len();
            let preserve_pre_ws = style.white_space == WhiteSpace::Pre
                || style.white_space == WhiteSpace::PreWrap;
            if preserve_pre_ws {
                emit_preformatted_fragments(
                    &transformed,
                    style.white_space == WhiteSpace::PreWrap,
                    fs,
                    custom_font_id,
                    bold,
                    italic,
                    color,
                    link,
                    deco,
                    out,
                    text_measure_cache,
                );
            } else if style.white_space == WhiteSpace::Nowrap {
                emit_nowrap_fragments(
                    &transformed,
                    fs,
                    custom_font_id,
                    bold,
                    italic,
                    color,
                    link,
                    deco,
                    out,
                    text_measure_cache,
                );
            } else {
                // Only `pre-line` keeps the line breaks among collapsed spaces.
                let lines = style.white_space == WhiteSpace::PreLine;
                for (index, part) in transformed.split(|c| lines && c == '\n').enumerate() {
                    if index > 0 {
                        out.push(forced_break(style));
                    }
                    emit_word_fragments(
                        if lines { part.trim_matches([' ', '\t', '\r']) } else { part },
                        fs,
                        custom_font_id,
                        bold,
                        italic,
                        color,
                        link.clone(),
                        deco,
                        style.word_spacing,
                        out,
                        text_measure_cache,
                    );
                }
            }
            // The font's measured height is the paint extent, not the
            // advance to the next line. CSS distributes extra leading
            // equally above and below the font, including negative values.
            // `finish_line` places the font within the advance.
            let advance = node
                .parent
                .and_then(|id| styles.get(id))
                .map_or(style.line_height, |parent| parent.line_height)
                .max(0);
            for frag in &mut out[start_idx..] {
                frag.layout_box.text_node = Some(node_id);
                if let Some(text) = frag.layout_box.text.as_deref().filter(|_| style.letter_spacing != 0) {
                    let extent = super::letter_spacing_extent(style.letter_spacing, text);
                    frag.layout_box.letter_spacing = style.letter_spacing;
                    frag.width += extent;
                    if frag.layout_box.width > 0 {
                        frag.layout_box.width += extent;
                    }
                }
                if frag.height > 0 && frag.layout_box.text.is_some() {
                    frag.layout_box.height = frag.height;
                    frag.height = advance;
                }
            }
            // Propagate inherited background color to newly emitted text fragments.
            if inherited_bg != 0 {
                for frag in &mut out[start_idx..] {
                    if frag.layout_box.bg_color == 0 {
                        frag.layout_box.bg_color = inherited_bg;
                    }
                }
            }
            // A background belongs to its own box. Only a text clip uses
            // glyphs from descendants as the background's painting area.
            let mut paint_ancestor = dom.get(node_id).parent;
            while let Some(parent_id) = paint_ancestor {
                if let Some(parent_style) = styles.get(parent_id) {
                    if matches!(
                        parent_style.background_clip,
                        crate::style::BackgroundClipVal::Text
                    ) {
                        for frag in &mut out[start_idx..] {
                            frag.layout_box.background_clip = parent_style.background_clip;
                            frag.layout_box.background_image =
                                parent_style.background_image.clone();
                        }
                        break;
                    }
                }
                paint_ancestor = dom.get(parent_id).parent;
            }
            // Resolve web font ID from font-family.
            if custom_font_id != 0 {
                for frag in &mut out[start_idx..] {
                    frag.layout_box.custom_font_id = custom_font_id;
                }
            }
            if matches!(style.visibility, Visibility::Hidden | Visibility::Collapse) {
                for frag in &mut out[start_idx..] {
                    frag.layout_box.visibility_hidden = true;
                }
            }
        }
        NodeType::Element { tag, .. } => {
            let fragment_start = out.len();
            // Handle <br>
            if *tag == Tag::Br {
                let mut brk = LayoutBox::new(Some(node_id), BoxType::Inline);
                brk.font_size = font_size_px(style);
                // An empty text run keeps the line on the baseline of its font.
                brk.text = Some(String::new());
                brk.visibility_hidden =
                    matches!(style.visibility, Visibility::Hidden | Visibility::Collapse);
                out.push(InlineFragment {
                    width: 0,
                    // A forced break generates a line even without text.
                    // Use the CSS advance so line-height:0 stays collapsed.
                    height: style.line_height.max(0),
                    layout_box: brk,
                    breaks_after: true,
                });
                return;
            }

            // Handle inline <iframe> as a replaced element backed by a host
            // rendered snapshot image.
            if matches!(*tag,Tag::Iframe|Tag::Canvas|Tag::Video) {
                let mut frame = build_empty_inline_visual_box(node_id, style);
                let (margin_top, margin_right, margin_bottom, margin_left) =
                    resolve_margins(style, available_width);
                frame.box_type = BoxType::Inline;
                frame.margin.left = margin_left;
                frame.margin.right = margin_right;
                frame.margin.top = margin_top;
                frame.margin.bottom = margin_bottom;
                frame.x = frame.margin.left;
                frame.y = frame.margin.top;
                let horizontal_border = frame.border_left_width + frame.border_right_width;
                let vertical_border = frame.border_top_width + frame.border_bottom_width;
                let horizontal_non_content =
                    frame.padding.left + frame.padding.right + horizontal_border;
                let vertical_non_content =
                    frame.padding.top + frame.padding.bottom + vertical_border;
                let is_border_box = matches!(style.box_sizing, BoxSizing::BorderBox);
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
                            let border_box =
                                (available_width.max(0) as i64 * pct as i64 / 10000) as i32;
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
                            super::block::resolve_definite_block_calc((0, pct), parent_height)
                        }).map(resolve_specified_height)
                    })
                    .or_else(|| {
                        style.height_calc.and_then(|calc| {
                            super::block::resolve_definite_block_calc(calc, parent_height)
                        }).map(resolve_specified_height)
                    })
                    .or_else(|| {
                        dom.attr(node_id, "height")
                            .and_then(|v| v.parse::<i32>().ok())
                            .map(resolve_specified_height)
                    })
                    .unwrap_or(150)
                    .max(1);
                frame.width = content_w + horizontal_non_content;
                frame.height = content_h + vertical_non_content;
                frame.image_src = Some(match *tag {
                    Tag::Canvas => crate::canvas_snapshot_key(node_id),
                    Tag::Video => crate::video_snapshot_key(node_id, dom.attr(node_id, "controls").is_some()),
                    _ => crate::iframe_snapshot_key(node_id),
                });
                frame.image_width = Some(content_w);
                frame.image_height = Some(content_h);
                frame.object_fit = style.object_fit;
                out.push(InlineFragment {
                    width: frame.width + frame.margin.left + frame.margin.right,
                    height: frame.height + frame.margin.top + frame.margin.bottom,
                    layout_box: frame,
                    breaks_after: false,
                });
                return;
            }

            // Handle inline <img> — use available_width instead of hardcoded 300
            if *tag == Tag::Img || dom.has_tag_name(node_id, "a-img") || style.content_url.is_some() {
                let (iw, ih) = image_dimensions(dom, node_id, available_width, images, style.content_url.as_deref());
                let mut img = build_empty_inline_visual_box(node_id, style);
                super::apply_transform_rotation(&mut img, style);
                let (margin_top, margin_right, margin_bottom, margin_left) =
                    resolve_margins(style, available_width);
                img.box_type = BoxType::Inline;
                img.margin.left = margin_left;
                img.margin.right = margin_right;
                img.margin.top = margin_top;
                img.margin.bottom = margin_bottom;
                img.x = img.margin.left;
                img.y = img.margin.top;
                let horizontal_border = img.border_left_width + img.border_right_width;
                let vertical_border = img.border_top_width + img.border_bottom_width;
                let horizontal_non_content =
                    img.padding.left + img.padding.right + horizontal_border;
                let vertical_non_content = img.padding.top + img.padding.bottom + vertical_border;
                let is_border_box = matches!(style.box_sizing, BoxSizing::BorderBox);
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
                let mut content_w = iw.max(1);
                let mut content_h = ih.max(1);
                let specified_w = style
                    .width
                    .map(resolve_specified_width)
                    .or_else(|| {
                        style.width_pct.map(|pct| {
                            let border_box =
                                (available_width.max(0) as i64 * pct as i64 / 10000) as i32;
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
                match (specified_w, specified_h) {
                    (Some(w), Some(h)) => {
                        content_w = w.max(1);
                        content_h = h.max(1);
                    }
                    (Some(w), None) => {
                        content_w = w.max(1);
                        if iw > 0 {
                            content_h = ((ih as i64 * content_w as i64) / iw as i64).max(1) as i32;
                        }
                    }
                    (None, Some(h)) => {
                        content_h = h.max(1);
                        if ih > 0 {
                            content_w = ((iw as i64 * content_h as i64) / ih as i64).max(1) as i32;
                        }
                    }
                    (None, None) => {}
                }
                if let Some(max_h) = resolved_max_h {
                    if content_h > max_h.max(0) {
                        content_h = max_h.max(0);
                        if ih > 0 {
                            content_w = ((iw as i64 * content_h as i64) / ih as i64).max(1) as i32;
                        }
                    }
                }
                if let Some(max_w) = resolved_max_w {
                    if content_w > max_w.max(0) {
                        content_w = max_w.max(0);
                        if iw > 0 {
                            content_h = ((ih as i64 * content_w as i64) / iw as i64).max(1) as i32;
                        }
                    }
                }
                img.image_src = style.content_url.clone().or_else(|| dom.image_url(node_id));
                img.image_width = Some(content_w);
                img.image_height = Some(content_h);
                img.object_fit = style.object_fit;
                img.object_position_x = style.object_position_x;
                img.object_position_x_is_percent = style.object_position_x_is_percent;
                img.object_position_y = style.object_position_y;
                img.object_position_y_is_percent = style.object_position_y_is_percent;
                img.width = content_w + img.padding.left + img.padding.right + horizontal_border;
                img.height = content_h + img.padding.top + img.padding.bottom + vertical_border;
                let (frag_w, frag_h) = inline_replaced_fragment_metrics(&img);
                out.push(InlineFragment {
                    width: frag_w,
                    height: frag_h,
                    layout_box: img,
                    breaks_after: false,
                });
                return;
            }

            // Handle inline <svg> as replaced element.
            if *tag == Tag::Svg {
                let key = super::svg_inline_key(node_id);
                let (iw, ih) = super::svg_intrinsic_dimensions(dom, images, node_id);
                let mut img = build_empty_inline_visual_box(node_id, style);
                super::apply_transform_rotation(&mut img, style);
                let (margin_top, margin_right, margin_bottom, margin_left) =
                    resolve_margins(style, available_width);
                img.box_type = BoxType::Inline;
                img.margin.left = margin_left;
                img.margin.right = margin_right;
                img.margin.top = margin_top;
                img.margin.bottom = margin_bottom;
                img.x = img.margin.left;
                img.y = img.margin.top;
                let horizontal_border = img.border_left_width + img.border_right_width;
                let vertical_border = img.border_top_width + img.border_bottom_width;
                let horizontal_non_content =
                    img.padding.left + img.padding.right + horizontal_border;
                let vertical_non_content = img.padding.top + img.padding.bottom + vertical_border;
                let is_border_box = matches!(style.box_sizing, BoxSizing::BorderBox);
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
                let parent_definite_size = dom
                    .get(node_id)
                    .parent
                    .and_then(|pid| styles.get(pid))
                    .and_then(
                        |parent_style| match (parent_style.width, parent_style.height) {
                            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                            _ => None,
                        },
                    );
                let mut content_w = iw.min(available_width.max(1));
                let mut content_h = if iw > 0 && content_w < iw {
                    ((ih as i64 * content_w as i64) / iw as i64).max(1) as i32
                } else {
                    ih.max(1)
                };
                let specified_w = style
                    .width
                    .map(resolve_specified_width)
                    .or_else(|| {
                        style.width_pct.map(|pct| {
                            let border_box =
                                (available_width.max(0) as i64 * pct as i64 / 10000) as i32;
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
                match (specified_w, specified_h) {
                    (Some(w), Some(h)) => {
                        content_w = w.max(1);
                        content_h = h.max(1);
                    }
                    (Some(w), None) => {
                        content_w = w.max(1);
                        if iw > 0 {
                            content_h = ((ih as i64 * content_w as i64) / iw as i64).max(1) as i32;
                        }
                    }
                    (None, Some(h)) => {
                        content_h = h.max(1);
                        if ih > 0 {
                            content_w = ((iw as i64 * content_h as i64) / ih as i64).max(1) as i32;
                        }
                    }
                    (None, None) => {
                        if dom.attr(node_id, "width").is_none()
                            && dom.attr(node_id, "height").is_none()
                        {
                            if let Some((parent_w, parent_h)) = parent_definite_size {
                                content_w = parent_w.max(1);
                                content_h = parent_h.max(1);
                            }
                        }
                    }
                }
                if let Some(max_h) = resolved_max_h {
                    if content_h > max_h.max(0) {
                        content_h = max_h.max(0);
                        if ih > 0 {
                            content_w = ((iw as i64 * content_h as i64) / ih as i64).max(1) as i32;
                        }
                    }
                }
                if let Some(max_w) = resolved_max_w {
                    if content_w > max_w.max(0) {
                        content_w = max_w.max(0);
                        if iw > 0 {
                            content_h = ((ih as i64 * content_w as i64) / iw as i64).max(1) as i32;
                        }
                    }
                }
                img.image_src = Some(key);
                img.image_width = Some(content_w);
                img.image_height = Some(content_h);
                img.object_fit = style.object_fit;
                img.object_position_x = style.object_position_x;
                img.object_position_x_is_percent = style.object_position_x_is_percent;
                img.object_position_y = style.object_position_y;
                img.object_position_y_is_percent = style.object_position_y_is_percent;
                img.width = content_w + img.padding.left + img.padding.right + horizontal_border;
                img.height = content_h + img.padding.top + img.padding.bottom + vertical_border;
                let (frag_w, frag_h) = inline_replaced_fragment_metrics(&img);
                out.push(InlineFragment {
                    width: frag_w,
                    height: frag_h,
                    layout_box: img,
                    breaks_after: false,
                });
                return;
            }

            // Handle <input>
            if *tag == Tag::Input {
                emit_input_fragment(dom, styles, node_id, out, available_width);
                return;
            }

            // Render only plain-text buttons as native form controls.
            // Rich buttons with SVG/text children should keep their DOM content.
            if *tag == Tag::Button && super::button_uses_native_control(dom, node_id, &styles[node_id]) {
                emit_button_fragment(dom, styles, node_id, out);
                return;
            }

            // Handle <textarea>
            if *tag == Tag::Textarea {
                if textarea_should_use_single_line_search(dom, node_id) {
                    let style = styles.get(node_id);
                    let cols = dom
                        .attr(node_id, "cols")
                        .and_then(parse_attr_int)
                        .unwrap_or(20)
                        .max(1);
                    let resolve_control_width = |fallback: i32| -> i32 {
                        if let Some(style) = style {
                            if let Some(w) = style.width {
                                return w.max(1);
                            }
                            if let Some(pct) = style.width_pct {
                                return ((available_width.max(0) as i64 * pct as i64) / 10000).max(1)
                                    as i32;
                            }
                            if let Some((px100, pct100)) = style.width_calc {
                                return (px100 / 100
                                    + (available_width.max(0) as i64 * pct100 as i64 / 10000)
                                        as i32)
                                    .max(1);
                            }
                        }
                        fallback.max(1)
                    };
                    let resolve_control_height = |fallback: i32| -> i32 {
                        if let Some(style) = style {
                            if let Some(h) = style.height {
                                return h.max(1);
                            }
                            if let Some((px100, _pct100)) = style.height_calc {
                                return (px100 / 100).max(1);
                            }
                        }
                        fallback.max(1)
                    };
                    let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
                    apply_inline_control_style(&mut tf, style);
                    let (w, h) = inline_control_outer_size(
                        style,
                        resolve_control_width((cols * 8).max(120)),
                        resolve_control_height(28),
                    );
                    tf.form_field = Some(FormFieldKind::TextInput);
                    // Google and several modern sites expose their search box
                    // as `<textarea name=q rows=1>` so JS can grow it for
                    // rich input.  Render it as a plain one-line text control:
                    // using the OS SearchField would inject native icons and
                    // padding that author CSS did not ask for.
                    tf.form_is_search = false;
                    tf.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
                    tf.form_value = dom.attr(node_id, "value").map(String::from).or_else(|| {
                        let text = dom.text_content(node_id);
                        let trimmed = text.trim();
                        if trimmed.is_empty() {
                            None
                        } else {
                            Some(String::from(trimmed))
                        }
                    });
                    tf.form_disabled = dom.attr(node_id, "disabled").is_some();
                    tf.form_readonly = dom.attr(node_id, "readonly").is_some();
                    tf.form_required = dom.attr(node_id, "required").is_some();
                    out.push(InlineFragment {
                        width: w,
                        height: h,
                        layout_box: tf,
                        breaks_after: false,
                    });
                    return;
                }

                let cols = dom
                    .attr(node_id, "cols")
                    .and_then(parse_attr_int)
                    .unwrap_or(20);
                let rows = dom
                    .attr(node_id, "rows")
                    .and_then(parse_attr_int)
                    .unwrap_or(2);
                let w = (cols * 8).max(80).min(600);
                let h = (rows * 18).max(28).min(400);
                let mut ta = LayoutBox::new(Some(node_id), BoxType::Inline);
                ta.form_field = Some(FormFieldKind::Textarea);
                ta.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
                ta.form_value = dom.attr(node_id, "value").map(String::from).or_else(|| {
                    let text = dom.text_content(node_id);
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(String::from(trimmed))
                    }
                });
                if node_id < styles.len() {
                    ta.background_color_specified = styles[node_id].background_color_specified;
                    ta.bg_color = styles[node_id].background_color;
                    ta.color = styles[node_id].color;
                    ta.accent_color = styles[node_id].accent_color;
                    ta.uses_dark_color_scheme =
                        styles[node_id].color_scheme == crate::style::ColorSchemeVal::Dark;
                }
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    layout_box: ta,
                    breaks_after: false,
                });
                return;
            }

            // Handle <select>
            if *tag == Tag::Select {
                // Collect all <option> items with their values and optgroup labels.
                // DropDown widget uses pipe-separated items.
                let mut labels = String::new();
                let mut values = String::new();
                let mut selected_idx: i32 = -1;
                let mut opt_count: i32 = 0;
                let mut first_enabled_idx: i32 = -1;
                let children = &dom.get(node_id).children;
                for &cid in children {
                    if dom.tag(cid) == Some(Tag::Optgroup) {
                        // Optgroup: add a disabled separator label (prefixed with "─ ")
                        let group_label = dom.attr(cid, "label").unwrap_or("");
                        if !labels.is_empty() {
                            labels.push('|');
                            values.push('|');
                        }
                        labels.push_str("\u{2500} ");
                        labels.push_str(group_label);
                        values.push_str("__optgroup__");
                        opt_count += 1;
                        // Process children of optgroup
                        let group_children = &dom.get(cid).children;
                        for &gcid in group_children {
                            if dom.tag(gcid) == Some(Tag::Option) {
                                let txt = dom.text_content(gcid);
                                let txt = txt.trim();
                                let val = dom.attr(gcid, "value").unwrap_or(txt);
                                if !labels.is_empty() {
                                    labels.push('|');
                                    values.push('|');
                                }
                                // Indent options within optgroup
                                labels.push_str("  ");
                                labels.push_str(txt);
                                values.push_str(val);
                                if dom.attr(gcid, "disabled").is_none() && first_enabled_idx < 0 {
                                    first_enabled_idx = opt_count;
                                }
                                if dom.attr(gcid, "selected").is_some() && selected_idx < 0 {
                                    selected_idx = opt_count;
                                }
                                opt_count += 1;
                            }
                        }
                    } else if dom.tag(cid) == Some(Tag::Option) {
                        let txt = dom.text_content(cid);
                        let txt = txt.trim();
                        let val = dom.attr(cid, "value").unwrap_or(txt);
                        if !labels.is_empty() {
                            labels.push('|');
                            values.push('|');
                        }
                        labels.push_str(txt);
                        values.push_str(val);
                        if dom.attr(cid, "disabled").is_none() && first_enabled_idx < 0 {
                            first_enabled_idx = opt_count;
                        }
                        if dom.attr(cid, "selected").is_some() && selected_idx < 0 {
                            selected_idx = opt_count;
                        }
                        opt_count += 1;
                    }
                }
                // Default to first enabled option if none explicitly selected.
                if selected_idx < 0 {
                    selected_idx = if first_enabled_idx >= 0 {
                        first_enabled_idx
                    } else {
                        0
                    };
                }

                // Determine display text for sizing.
                let selected_text = if selected_idx >= 0 {
                    labels
                        .split('|')
                        .nth(selected_idx as usize)
                        .unwrap_or("\u{00a0}")
                } else {
                    "\u{00a0}"
                };

                let is_multiple = dom.attr(node_id, "multiple").is_some();
                let size_attr: u32 = dom
                    .attr(node_id, "size")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(if is_multiple { 4 } else { 0 });
                let disabled = dom.attr(node_id, "disabled").is_some();
                let required = dom.attr(node_id, "required").is_some();

                let fs = font_size_px(style);
                let bold = is_bold(style);
                let italic = is_italic(style);
                let custom_font_id = style
                    .font_family
                    .as_ref()
                    .and_then(|family| crate::lookup_web_font_variant(family, style.font_weight.0, italic))
                    .unwrap_or(0);
                let (tw, _) =
                    text_measure_cache.measure(selected_text, fs, custom_font_id, bold, italic);
                // Width: max of all option widths + padding for arrow
                let mut max_w = tw;
                for opt_label in labels.split('|') {
                    let (ow, _) =
                        text_measure_cache.measure(opt_label, fs, custom_font_id, bold, italic);
                    if ow > max_w {
                        max_w = ow;
                    }
                }
                let w = (max_w + 36).max(80).min(400);
                let h = if size_attr > 1 {
                    // Listbox mode: show `size` rows.
                    (size_attr as i32 * (fs + 4)).max(28)
                } else {
                    28
                };

                let mut sel = LayoutBox::new(Some(node_id), BoxType::Inline);
                sel.form_field = Some(FormFieldKind::Select);
                sel.text = Some(String::from(selected_text));
                sel.font_size = fs;
                sel.bold = bold;
                sel.form_options = Some(labels);
                sel.form_option_values = Some(values);
                sel.form_selected_index = selected_idx;
                sel.form_multiple = is_multiple;
                sel.form_size = size_attr;
                sel.form_disabled = disabled;
                sel.form_required = required;
                if node_id < styles.len() {
                    sel.bg_color = styles[node_id].background_color;
                    sel.color = styles[node_id].color;
                    sel.accent_color = styles[node_id].accent_color;
                    sel.uses_dark_color_scheme =
                        styles[node_id].color_scheme == crate::style::ColorSchemeVal::Dark;
                }
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    layout_box: sel,
                    breaks_after: false,
                });
                return;
            }

            // Handle <progress>
            if *tag == Tag::Progress {
                let max_val: f32 = dom
                    .attr(node_id, "max")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(1.0);
                let cur_val: f32 = dom
                    .attr(node_id, "value")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let pct = if max_val > 0.0 {
                    (cur_val / max_val).min(1.0).max(0.0)
                } else {
                    0.0
                };

                // Store the percentage in form_value as an integer 0..1000
                // (fixed-point with 1 decimal, avoids format! / float-to-string).
                let pct_i = (pct * 1000.0) as i32;
                let mut pb = LayoutBox::new(Some(node_id), BoxType::Inline);
                apply_inline_control_style(&mut pb, styles.get(node_id));
                let (w, h) = inline_control_outer_size(
                    styles.get(node_id),
                    resolve_inline_control_width(styles.get(node_id), available_width, 200),
                    resolve_inline_control_height(styles.get(node_id), 20),
                );
                pb.form_field = Some(FormFieldKind::Progress);
                pb.width = w;
                pb.height = h;
                // Encode pct in form_value as "NNN" (0..1000).
                let mut val_str = String::new();
                let digits = [
                    (b'0' + (pct_i / 100 % 10) as u8) as char,
                    (b'0' + (pct_i / 10 % 10) as u8) as char,
                    (b'0' + (pct_i % 10) as u8) as char,
                ];
                for &d in &digits {
                    val_str.push(d);
                }
                if pct_i >= 1000 {
                    val_str.clear();
                    val_str.push('X');
                } // 100%
                pb.form_value = Some(val_str);
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    layout_box: pb,
                    breaks_after: false,
                });
                return;
            }

            // Handle <meter> (HTML §4.10.16)
            if *tag == Tag::Meter {
                let min_val: f32 = dom
                    .attr(node_id, "min")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let max_val: f32 = dom
                    .attr(node_id, "max")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(1.0);
                let cur_val: f32 = dom
                    .attr(node_id, "value")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let range = max_val - min_val;
                let pct = if range > 0.0 {
                    ((cur_val - min_val) / range).min(1.0).max(0.0)
                } else {
                    0.0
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
                let mut mb = LayoutBox::new(Some(node_id), BoxType::Inline);
                mb.form_field = Some(FormFieldKind::Meter);
                mb.width = 200;
                mb.height = 20;
                mb.form_value = Some(val_str);
                if node_id < styles.len() {
                    mb.bg_color = styles[node_id].background_color;
                    mb.color = styles[node_id].color;
                    mb.accent_color = styles[node_id].accent_color;
                    mb.uses_dark_color_scheme =
                        styles[node_id].color_scheme == crate::style::ColorSchemeVal::Dark;
                }
                out.push(InlineFragment {
                    width: 200,
                    height: 20,
                    layout_box: mb,
                    breaks_after: false,
                });
                return;
            }

            // CSS 2.1 §9.2.1.1: Block-level elements inside inline formatting context.
            // When a block-level box appears inside an inline context, it breaks the
            // inline formatting and is laid out as a block box on its own "line".
            // We treat it like an inline-block that fills available width and
            // forces a line break after.
            if matches!(
                style.display,
                Display::Block
                    | Display::FlowRoot
                    | Display::Flex
                    | Display::Grid
                    | Display::ListItem
            ) {
                use super::block::build_block;
                let mut block_box = build_block(
                    dom,
                    styles,
                    pseudo,
                    node_id,
                    available_width,
                    images,
                    viewport_w,
                    0,
                );
                let w = block_box.width + block_box.margin.left + block_box.margin.right;
                let h = block_box.height + block_box.margin.top + block_box.margin.bottom;
                // Skip empty blocks (no content, no padding/border) to avoid
                // spurious line breaks from empty containers like <ul></ul>.
                if h <= 0 && block_box.children.is_empty() {
                    return;
                }
                block_box.box_type = BoxType::InlineBlock;
                block_box.x = block_box.margin.left;
                block_box.y = block_box.margin.top;
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    layout_box: block_box,
                    breaks_after: true,
                });
                return;
            }

            // Handle display: inline-block / inline-flex / inline-grid — lay out as block, emit as inline fragment.
            if matches!(
                style.display,
                Display::InlineBlock | Display::InlineFlex | Display::InlineGrid
            ) {
                use super::block::build_block;
                let (_mt, mr, _mb, ml) = resolve_margins(style, available_width);
                // Shrink-to-fit: if no explicit width, use max-content so the box is only as
                // wide as its content (CSS §10.3.9 "Inline replaced elements, block-level
                // replaced elements in normal flow, and inline-block elements").
                let stf_w = if style.width.is_some() || style.width_pct.is_some() {
                    available_width // explicit width → honour it
                } else {
                    let preferred = super::flex::measure_max_content(
                        dom, styles, pseudo, node_id, images, viewport_w,
                    ).max(1);
                    // When a run cannot wrap, its minimum and preferred
                    // widths coincide. Let the outer scrollport clip the
                    // strip instead of wrapping its inline children.
                    if style.display == Display::InlineBlock
                        && style.white_space == WhiteSpace::Nowrap
                        && style.width_calc.is_none()
                    {
                        preferred
                    } else {
                        preferred.min(available_width).max(1)
                    }
                };
                let layout_width = if style.width.is_some() || style.width_pct.is_some() {
                    stf_w
                } else {
                    stf_w.saturating_add(ml.max(0)).saturating_add(mr.max(0))
                };
                let mut block_box = build_block(
                    dom,
                    styles,
                    pseudo,
                    node_id,
                    layout_width,
                    images,
                    viewport_w,
                    parent_height,
                );
                block_box.box_type = BoxType::InlineBlock;
                // Inline-level boxes use zero for horizontal auto margins.
                // Alignment is controlled by the enclosing line, not by the
                // block layout used to measure the contents.
                if style.margin_left_auto {
                    block_box.margin.left = 0;
                }
                if style.margin_right_auto {
                    block_box.margin.right = 0;
                }
                // build_block already applied relative and translate offsets.
                // Keep them visual only, without shifting the next fragment.
                block_box.x += block_box.margin.left;
                block_box.y += block_box.margin.top;
                let w = block_box.width + block_box.margin.left + block_box.margin.right;
                let h = block_box.height + block_box.margin.top + block_box.margin.bottom;
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    layout_box: block_box,
                    breaks_after: false,
                });
                return;
            }

            // Recurse into inline children, applying inline margin/padding.
            let (_mt, mr, _mb, ml) = resolve_margins(style, available_width);
            let pl = style.padding_left.max(0);
            let pr = style.padding_right.max(0);

            // Left margin + padding → insert spacer.
            // The box of the element starts between its margin and its border.
            let mut edge = |width: i32, start: bool, out: &mut Vec<InlineFragment>, cache: &mut TextMeasureCache| {
                if width != 0 {
                    (if start { &mut cache.leading } else { &mut cache.trailing }).push(out.len());
                    out.push(InlineFragment {
                        width,
                        height: 0,
                        layout_box: LayoutBox::new(None, BoxType::Inline),
                        breaks_after: false,
                    });
                }
            };
            let own_box = (paints_inline_box(style) || style.position != Position::Static
                || has_positioned_pseudo(pseudo, node_id)).then(|| text_measure_cache.boxes.len());
            edge(ml, true, out, text_measure_cache);
            if own_box.is_some() {
                let start = out.len();
                text_measure_cache.boxes.push(InlineBox { node_id, start, end: start });
            }
            edge(style.border_left.width.max(0) + pl, true, out, text_measure_cache);

            if let Some(ps) = pseudo.before.get(node_id).and_then(|p| p.as_deref()) {
                push_generated_fragment(ps, available_width, images, viewport_w, text_measure_cache, out);
            }

            let children = pseudo.children(dom, node_id);
            let child_bg = if style.background_color != 0 && !paints_inline_box(style) {
                style.background_color
            } else {
                inherited_bg
            };

            // CSS 2.1 §9.2.1.1: When an inline element contains block-level
            // children, whitespace-only text nodes between blocks are stripped
            // (they do not generate anonymous inline boxes).
            let has_block_child = children.iter().any(|&cid| {
                let cs = &styles[cid];
                cs.display != Display::None
                    && matches!(
                        cs.display,
                        Display::Block
                            | Display::FlowRoot
                            | Display::Flex
                            | Display::Grid
                            | Display::ListItem
                    )
            });
            let has_non_block_inline_content = children.iter().any(|&cid| {
                let cs = &styles[cid];
                if cs.display == Display::None {
                    return false;
                }
                match &dom.get(cid).node_type {
                    NodeType::Comment(_) => false,
                    NodeType::Text(t) => !t.trim().is_empty(),
                    NodeType::Element { .. } => !matches!(
                        cs.display,
                        Display::Block
                            | Display::FlowRoot
                            | Display::Flex
                            | Display::Grid
                            | Display::ListItem
                    ),
                }
            });

            for &cid in children {
                let cs = &styles[cid];
                if cs.display == Display::None {
                    continue;
                }
                // Skip whitespace-only text between block siblings.
                if has_block_child {
                    if let NodeType::Text(ref t) = dom.get(cid).node_type {
                        if t.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')) {
                            continue;
                        }
                    }
                }
                collect_inline_fragments(
                    dom,
                    styles,
                    pseudo,
                    cid,
                    out,
                    text_measure_cache,
                    available_width,
                    images,
                    child_bg,
                    viewport_w,
                    parent_height,
                );
            }

            if has_block_child && !has_non_block_inline_content && inline_box_has_visuals(style) {
                let mut continuation = build_empty_inline_visual_box(node_id, style);
                let continuation_w = continuation.padding.left
                    + continuation.padding.right
                    + continuation.border_left_width
                    + continuation.border_right_width;
                let continuation_h = style.line_height.max(font_size_px(style)).max(
                    continuation.padding.top
                        + continuation.padding.bottom
                        + continuation.border_top_width
                        + continuation.border_bottom_width,
                );
                continuation.width = continuation_w.max(0);
                continuation.height = continuation_h.max(0);
                out.push(InlineFragment {
                    width: continuation.width,
                    height: continuation.height,
                    layout_box: continuation,
                    breaks_after: false,
                });
            }

            if let Some(ps) = pseudo.after.get(node_id).and_then(|p| p.as_deref()) {
                push_generated_fragment(ps, available_width, images, viewport_w, text_measure_cache, out);
            }

            // Right padding + margin → insert spacer.
            edge(style.border_right.width.max(0) + pr, false, out, text_measure_cache);
            if let Some(index) = own_box {
                // An empty element still has its box.
                let start = text_measure_cache.boxes[index].start;
                if out[start..].iter().all(|fragment| fragment.layout_box.is_out_of_flow) {
                    out.push(InlineFragment {
                        width: 0,
                        height: 0,
                        layout_box: LayoutBox::new(None, BoxType::Inline),
                        breaks_after: false,
                    });
                }
                text_measure_cache.boxes[index].end = out.len();
            }
            edge(mr, false, out, text_measure_cache);

            let shift = inline_shift(style, node.parent.and_then(|id| styles.get(id)));
            if shift != 0 {
                for frag in out.iter_mut().skip(fragment_start) {
                    frag.layout_box.baseline_shift += shift;
                }
            }

            if style.position == Position::Relative {
                let dx = {
                    let left =
                        resolve_inset(style.left_offset, style.left_calc, available_width, true);
                    let right =
                        resolve_inset(style.right_offset, style.right_calc, available_width, true);
                    left.unwrap_or_else(|| right.map(|v| -v).unwrap_or(0))
                };
                let dy = {
                    let top = resolve_inset(style.top, style.top_calc, available_width, true);
                    let bottom = resolve_inset(
                        style.bottom_offset,
                        style.bottom_calc,
                        available_width,
                        true,
                    );
                    top.unwrap_or_else(|| bottom.map(|v| -v).unwrap_or(0))
                };
                if dx != 0 || dy != 0 {
                    for frag in out.iter_mut().skip(fragment_start) {
                        frag.layout_box.x += dx;
                        frag.layout_box.y += dy;
                    }
                }
            }
        }
    }
}

/// Emit fragments for nowrap text (no line breaking within words or between them).
fn emit_nowrap_fragments(
    text: &str,
    font_size: i32,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: TextDeco,
    out: &mut Vec<InlineFragment>,
    text_measure_cache: &mut TextMeasureCache,
) {
    let collapsed = collapse_whitespace(text);
    if collapsed.is_empty() {
        return;
    }
    let custom_font_id = usable_text_font_id(
        &collapsed,
        font_size,
        custom_font_id,
        bold,
        italic,
        text_measure_cache,
    );
    let (w, h) = text_measure_cache.measure(&collapsed, font_size, custom_font_id, bold, italic);
    let mut wbox = LayoutBox::new_text(collapsed, font_size, bold, italic, color);
    wbox.custom_font_id = custom_font_id;
    wbox.link_url = link;
    wbox.text_decoration = deco;
    out.push(InlineFragment {
        width: w,
        height: h,
        layout_box: wbox,
        breaks_after: false,
    });
}

fn usable_text_font_id(
    text: &str,
    font_size: i32,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    text_measure_cache: &mut TextMeasureCache,
) -> u32 {
    if custom_font_id == 0 || text.trim().is_empty() {
        return custom_font_id;
    }
    let (w, _) = text_measure_cache.measure(text, font_size, custom_font_id, bold, italic);
    if w <= 0 {
        0
    } else {
        custom_font_id
    }
}

/// Collapse whitespace sequences to single spaces.
fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_ws = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

/// Emit an `<input>` form field fragment.
fn emit_input_fragment(
    dom: &Dom,
    styles: &[ComputedStyle],
    node_id: NodeId,
    out: &mut Vec<InlineFragment>,
    available_width: i32,
) {
    let first = out.len();
    let input_type = dom.attr(node_id, "type").unwrap_or("text");
    let mut lower_buf = [0u8; 16];
    let lower = ascii_lower_str(input_type, &mut lower_buf);
    let style = styles.get(node_id);

    let resolve_control_width = |fallback: i32| -> i32 {
        if let Some(style) = style {
            if let Some(w) = style.width {
                return w.max(1);
            }
            if let Some(pct) = style.width_pct {
                return ((available_width.max(0) as i64 * pct as i64) / 10000).max(1) as i32;
            }
            if let Some((px100, pct100)) = style.width_calc {
                return (px100 / 100
                    + (available_width.max(0) as i64 * pct100 as i64 / 10000) as i32)
                    .max(1);
            }
        }
        fallback.max(1)
    };

    let resolve_control_height = |fallback: i32| -> i32 {
        if let Some(style) = style {
            if let Some(h) = style.height {
                return h.max(1);
            }
            if let Some((px100, _pct100)) = style.height_calc {
                return (px100 / 100).max(1);
            }
        }
        fallback.max(1)
    };

    // Propagate CSS-declared background and text colors to the fragment so the
    // renderer can apply them to the native widget instead of its theme default.
    let (css_accent, uses_dark_color_scheme) = if node_id < styles.len() {
        (
            styles[node_id].accent_color,
            styles[node_id].color_scheme == crate::style::ColorSchemeVal::Dark,
        )
    } else {
        (0, false)
    };

    match lower {
        "hidden" => {
            // Hidden inputs have no visual representation but must be tracked
            // for form submission. Create a zero-size layout box.
            let mut hid = LayoutBox::new(Some(node_id), BoxType::Inline);
            hid.form_field = Some(FormFieldKind::Hidden);
            hid.form_value = dom.attr(node_id, "value").map(String::from);
            hid.accent_color = css_accent;
            hid.uses_dark_color_scheme = uses_dark_color_scheme;
            out.push(InlineFragment {
                width: 0,
                height: 0,
                layout_box: hid,
                breaks_after: false,
            });
            return;
        }
        "checkbox" => {
            let mut cb = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut cb, style);
            cb.form_field = Some(FormFieldKind::Checkbox);
            cb.form_checked = dom.attr(node_id, "checked").is_some();
            cb.form_disabled = dom.attr(node_id, "disabled").is_some();
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(20),
                resolve_control_height(20),
            );
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: cb,
                breaks_after: false,
            });
        }
        "radio" => {
            let mut rb = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut rb, style);
            rb.form_field = Some(FormFieldKind::Radio);
            rb.form_checked = dom.attr(node_id, "checked").is_some();
            rb.form_disabled = dom.attr(node_id, "disabled").is_some();
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(20),
                resolve_control_height(20),
            );
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: rb,
                breaks_after: false,
            });
        }
        "submit" | "button" => {
            let label = dom.attr(node_id, "value").unwrap_or("Submit");
            let mut btn = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut btn, style);
            let (bw, _) = measure_text(
                label,
                btn.font_size,
                btn.custom_font_id,
                btn.bold,
                btn.italic,
            );
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width((bw + 24).max(60)),
                resolve_control_height(28),
            );
            btn.form_field = Some(if lower == "button" {
                FormFieldKind::ButtonEl
            } else {
                FormFieldKind::Submit
            });
            btn.text = Some(String::from(label));
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: btn,
                breaks_after: false,
            });
        }
        "reset" => {
            let label = dom.attr(node_id, "value").unwrap_or("Reset");
            let mut btn = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut btn, style);
            let (bw, _) = measure_text(
                label,
                btn.font_size,
                btn.custom_font_id,
                btn.bold,
                btn.italic,
            );
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width((bw + 24).max(60)),
                resolve_control_height(28),
            );
            btn.form_field = Some(FormFieldKind::Reset);
            btn.text = Some(String::from(label));
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: btn,
                breaks_after: false,
            });
        }
        "password" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(size_attr_width(dom, node_id, 200)),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Password);
            tf.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "range" => {
            // HTML5 range slider.
            let min_val: f32 = dom
                .attr(node_id, "min")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(0.0);
            let max_val: f32 = dom
                .attr(node_id, "max")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(100.0);
            let cur_val: f32 = dom
                .attr(node_id, "value")
                .and_then(|s| s.parse::<f32>().ok())
                .unwrap_or(50.0);
            let pct = if max_val > min_val {
                ((cur_val - min_val) / (max_val - min_val))
                    .min(1.0)
                    .max(0.0)
            } else {
                0.5
            };

            // Encode percentage as integer 0..1000 in form_value.
            let pct_i = (pct * 1000.0) as i32;
            let mut val_str = String::new();
            let digits = [
                (b'0' + (pct_i / 100 % 10) as u8) as char,
                (b'0' + (pct_i / 10 % 10) as u8) as char,
                (b'0' + (pct_i % 10) as u8) as char,
            ];
            for &d in &digits {
                val_str.push(d);
            }
            if pct_i >= 1000 {
                val_str.clear();
                val_str.push('X');
            } // 100%
            let mut rng = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut rng, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(200),
                resolve_control_height(28),
            );
            rng.form_field = Some(FormFieldKind::Range);
            rng.form_value = Some(val_str);
            rng.form_disabled = dom.attr(node_id, "disabled").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: rng,
                breaks_after: false,
            });
        }
        "number" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(size_attr_width(dom, node_id, 150)),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Number);
            tf.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_min = dom.attr(node_id, "min").map(String::from);
            tf.form_max = dom.attr(node_id, "max").map(String::from);
            tf.form_step = dom.attr(node_id, "step").map(String::from);
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_readonly = dom.attr(node_id, "readonly").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "color" => {
            let mut cb = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut cb, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(44),
                resolve_control_height(28),
            );
            cb.form_field = Some(FormFieldKind::Color);
            cb.form_value = dom.attr(node_id, "value").map(String::from);
            cb.form_disabled = dom.attr(node_id, "disabled").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: cb,
                breaks_after: false,
            });
        }
        "file" => {
            let label = "Choose File";
            let mut fb = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut fb, style);
            let (bw, _) = measure_text(label, fb.font_size, fb.custom_font_id, fb.bold, fb.italic);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width((bw + 24).max(120)),
                resolve_control_height(28),
            );
            fb.form_field = Some(FormFieldKind::File);
            fb.text = Some(String::from(label));
            fb.form_disabled = dom.attr(node_id, "disabled").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: fb,
                breaks_after: false,
            });
        }
        "date" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(160),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Date);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_placeholder = Some(String::from("yyyy-mm-dd"));
            tf.form_min = dom.attr(node_id, "min").map(String::from);
            tf.form_max = dom.attr(node_id, "max").map(String::from);
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "time" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(120),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Time);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_placeholder = Some(String::from("hh:mm"));
            tf.form_min = dom.attr(node_id, "min").map(String::from);
            tf.form_max = dom.attr(node_id, "max").map(String::from);
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "datetime-local" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(230),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::DatetimeLocal);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_placeholder = Some(String::from("yyyy-mm-ddThh:mm"));
            tf.form_min = dom.attr(node_id, "min").map(String::from);
            tf.form_max = dom.attr(node_id, "max").map(String::from);
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "month" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(140),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Month);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_placeholder = Some(String::from("yyyy-mm"));
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        "week" => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(140),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::Week);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_placeholder = Some(String::from("yyyy-Www"));
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
        _ => {
            let mut tf = LayoutBox::new(Some(node_id), BoxType::Inline);
            apply_inline_control_style(&mut tf, style);
            let (w, h) = inline_control_outer_size(
                style,
                resolve_control_width(size_attr_width(dom, node_id, 200)),
                resolve_control_height(28),
            );
            tf.form_field = Some(FormFieldKind::TextInput);
            tf.form_is_search = lower == "search";
            tf.form_placeholder = dom.attr(node_id, "placeholder").map(String::from);
            tf.form_value = dom.attr(node_id, "value").map(String::from);
            tf.form_disabled = dom.attr(node_id, "disabled").is_some();
            tf.form_readonly = dom.attr(node_id, "readonly").is_some();
            tf.form_required = dom.attr(node_id, "required").is_some();
            tf.form_pattern = dom.attr(node_id, "pattern").map(String::from);
            tf.form_maxlength = dom
                .attr(node_id, "maxlength")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(-1);
            tf.form_minlength = dom
                .attr(node_id, "minlength")
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(-1);
            tf.form_datalist = collect_datalist_suggestions(dom, node_id);
            out.push(InlineFragment {
                width: w,
                height: h,
                layout_box: tf,
                breaks_after: false,
            });
        }
    }
    // A control's border box is the hit target. The line advances by
    // its margin box, which can be narrower when controls overlap.
    if let (Some(style), Some(frag)) = (style, out.get_mut(first)) {
        let (top, right, bottom, left) = resolve_margins(style, available_width);
        let bx = &mut frag.layout_box;
        bx.margin = super::edges_from(top, right, bottom, left);
        bx.width = frag.width;
        bx.height = frag.height;
        bx.x += left;
        bx.y += top;
        frag.width = frag.width.saturating_add(left).saturating_add(right);
        frag.height = frag.height.saturating_add(top).saturating_add(bottom);
    }
}

/// Collect pipe-separated suggestions from a `<datalist>` referenced by the `list` attribute.
/// Returns None if no datalist is found, or Some(pipe_separated_options).
fn collect_datalist_suggestions(dom: &Dom, input_node_id: NodeId) -> Option<String> {
    let list_id = dom.attr(input_node_id, "list")?;
    if list_id.is_empty() {
        return None;
    }
    // Find the <datalist> element with matching id.
    for i in 0..dom.nodes.len() {
        if dom.tag(i) == Some(Tag::Datalist) {
            if dom.attr(i, "id") == Some(list_id) {
                let mut suggestions = String::new();
                let children = &dom.get(i).children;
                for &cid in children {
                    if dom.tag(cid) == Some(Tag::Option) {
                        let val = dom.attr(cid, "value").unwrap_or("");
                        let label = dom.attr(cid, "label").unwrap_or(val);
                        let text = if !val.is_empty() { val } else { label };
                        if !text.is_empty() {
                            if !suggestions.is_empty() {
                                suggestions.push('|');
                            }
                            suggestions.push_str(text);
                        }
                    }
                }
                if !suggestions.is_empty() {
                    return Some(suggestions);
                }
                return None;
            }
        }
    }
    None
}

/// Emit a `<button>` form field fragment.
fn emit_button_fragment(
    dom: &Dom,
    styles: &[ComputedStyle],
    node_id: NodeId,
    out: &mut Vec<InlineFragment>,
) {
    let text = dom.text_content(node_id);
    let label = text.trim();
    let label = if label.is_empty() { "Button" } else { label };
    let style = &styles[node_id];
    let custom_font_id = style
        .font_family
        .as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, style.font_weight.0, is_italic(style)))
        .unwrap_or(0);
    let (bw, _) = measure_text(
        label,
        font_size_px(style),
        custom_font_id,
        is_bold(style),
        is_italic(style),
    );
    let w = (bw + 24).max(60);
    let btn_type = dom.attr(node_id, "type").unwrap_or("submit");
    let kind = match btn_type {
        "submit" => FormFieldKind::Submit,
        "reset" => FormFieldKind::Reset,
        _ => FormFieldKind::ButtonEl,
    };
    let mut btn = LayoutBox::new(Some(node_id), BoxType::Inline);
    btn.form_field = Some(kind);
    btn.text = Some(String::from(label));
    // Apply CSS colors so the renderer can style the button widget.
    if node_id < styles.len() {
        btn.bg_color = styles[node_id].background_color;
        btn.color = styles[node_id].color;
    }
    out.push(InlineFragment {
        width: w,
        height: 28,
        layout_box: btn,
        breaks_after: false,
    });
}

/// Emit word fragments for normal text (collapse whitespace, break on words).
fn emit_word_fragments(
    text: &str,
    font_size: i32,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: TextDeco,
    word_spacing: i32,
    out: &mut Vec<InlineFragment>,
    text_measure_cache: &mut TextMeasureCache,
) {
    // Split only at collapsible spaces, as in measure_collapsed_text_width.
    // In particular, keep NBSP and narrow NBSP inside the measured word.
    if text.is_empty() {
        return;
    }
    let bytes = text.as_bytes();
    let has_leading_space = is_ascii_ws(bytes[0]);
    let has_trailing_space = bytes.len() > 1 && is_ascii_ws(bytes[bytes.len() - 1]);
    let mut words = text
        .split([' ', '\t', '\n', '\r'])
        .filter(|s| !s.is_empty())
        .peekable();
    if words.peek().is_none() {
        // Whitespace-only text node (e.g. "\n  " between block siblings).
        // Per CSS §9.2.1 and white-space:normal collapsing rules, such nodes
        // collapse to a single space CHARACTER but must NOT contribute any line
        // height — otherwise every indentation newline between block children of
        // an inline element (like <a-menu>) would add ~19 px of phantom height.
        // We emit a zero-height space so the word-spacing gap is preserved without
        // affecting the line box height calculation.
        if has_leading_space {
            let font_id = usable_text_font_id(
                " ",
                font_size,
                custom_font_id,
                bold,
                italic,
                text_measure_cache,
            );
            let (sw, _sh) = text_measure_cache.measure(" ", font_size, font_id, bold, italic);
            let mut space_box =
                LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
            space_box.custom_font_id = font_id;
            space_box.link_url = link.clone();
            space_box.text_decoration = deco;
            out.push(InlineFragment {
                width: sw + word_spacing,
                height: 0, // No height: whitespace-only nodes must not set line height
                layout_box: space_box,
                breaks_after: false,
            });
        }
        return;
    }

    if has_leading_space {
        let font_id = usable_text_font_id(
            " ",
            font_size,
            custom_font_id,
            bold,
            italic,
            text_measure_cache,
        );
        let (sw, sh) = text_measure_cache.measure(" ", font_size, font_id, bold, italic);
        let mut space_box = LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
        space_box.custom_font_id = font_id;
        space_box.link_url = link.clone();
        space_box.text_decoration = deco;
        out.push(InlineFragment {
            width: sw + word_spacing,
            height: sh,
            layout_box: space_box,
            breaks_after: false,
        });
    }

    while let Some(word) = words.next() {
        let font_id = usable_text_font_id(
            word,
            font_size,
            custom_font_id,
            bold,
            italic,
            text_measure_cache,
        );
        let (ww, wh) = text_measure_cache.measure(word, font_size, font_id, bold, italic);
        let mut wbox = LayoutBox::new_text(String::from(word), font_size, bold, italic, color);
        wbox.custom_font_id = font_id;
        wbox.link_url = link.clone();
        wbox.text_decoration = deco;
        out.push(InlineFragment {
            width: ww,
            height: wh,
            layout_box: wbox,
            breaks_after: false,
        });

        let need_space = words.peek().is_some() || has_trailing_space;
        if need_space {
            let space_font_id = usable_text_font_id(
                " ",
                font_size,
                custom_font_id,
                bold,
                italic,
                text_measure_cache,
            );
            let (sw, sh) = text_measure_cache.measure(" ", font_size, space_font_id, bold, italic);
            // Apply word-spacing: add extra pixels to space between words.
            let mut sbox = LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
            sbox.custom_font_id = space_font_id;
            sbox.link_url = link.clone();
            sbox.text_decoration = deco;
            out.push(InlineFragment {
                width: sw + word_spacing,
                height: sh,
                layout_box: sbox,
                breaks_after: false,
            });
        }
    }
}

fn trim_trailing_collapsible_spaces(line: &mut LayoutBox) {
    while matches!(
        line.children.last().and_then(|child| child.text.as_deref()),
        Some(" ")
    ) {
        line.children.pop();
    }
}

/// Emit fragments for preformatted text (preserve whitespace, break on \n).
fn emit_preformatted_fragments(
    text: &str,
    wrap: bool,
    font_size: i32,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: TextDeco,
    out: &mut Vec<InlineFragment>,
    text_measure_cache: &mut TextMeasureCache,
) {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        let start = i;
        // A pre-wrap line has soft break opportunities at the end of
        // each run of spaces. Keep the whole run with its preceding word.
        while i < len && bytes[i] != b'\n' {
            let space = matches!(bytes[i], b' ' | b'\t');
            i += 1;
            if wrap && space && i < len && !matches!(bytes[i], b' ' | b'\t') {
                break;
            }
        }

        if start < i {
            if let Ok(seg) = core::str::from_utf8(&bytes[start..i]) {
                let (sw, sh) =
                    text_measure_cache.measure(seg, font_size, custom_font_id, bold, italic);
                let mut sbox =
                    LayoutBox::new_text(String::from(seg), font_size, bold, italic, color);
                sbox.custom_font_id = custom_font_id;
                sbox.link_url = link.clone();
                sbox.text_decoration = deco;
                out.push(InlineFragment {
                    width: sw,
                    height: sh,
                    layout_box: sbox,
                    breaks_after: false,
                });
            }
        }

        if i < len && bytes[i] == b'\n' {
            let brk = LayoutBox::new(None, BoxType::Inline);
            out.push(InlineFragment {
                width: 0,
                height: if font_size > 0 { font_size } else { 16 },
                layout_box: brk,
                breaks_after: true,
            });
            i += 1;
        }
    }
}
