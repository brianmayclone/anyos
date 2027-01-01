//! Inline layout: line-breaking, word wrapping, and inline element fragments.

mod bidi;

use crate::css::deferred::percent_of;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{
    FontSize,
    resolve_inset, resolve_margins, BoxSizing, ComputedStyle, Display, FloatVal, OverflowVal, Position,
    PseudoStyles, TextAlignVal, TextTransform, VerticalAlign, Visibility, WhiteSpace,
};
use crate::ImageCache;

use super::rare::set_rare;
use super::{
    apply_text_transform, ascii_lower_str, font_size_px, inherited_link,
    is_ascii_ws, is_bold, is_italic, measure_text_fine, whole_pixels, BoxType, FINE, FormFieldKind, LayoutBox,
};

/// Keep the inline advance and the intrinsic contribution of generated
/// text in sync. Margins belong to the advance, not the painted glyph box.
fn generated_text_metrics(
    ps: &ComputedStyle,
    available: i32,
    cache: Option<&mut TextMeasureCache>,
) -> Option<(i32, i32, u32, i32, i32)> {
    let text = ps.generated.content.as_deref()?;
    // Positioned content is no part of the line.
    if text.is_empty() || ps.display == Display::None || super::block::is_positioned_pseudo(ps) {
        return None;
    }
    let size = ps.font_size;
    let bold = is_bold(ps);
    let italic = is_italic(ps);
    let font = ps.font_family.as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, ps.font_cut(), italic))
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
    layout_box.font_size = style.font_size;
    layout_box.text = Some(String::new());
    InlineFragment { width: 0, height: style.line_height.max(0), drift: 0, layout_box, breaks_after: true }
}

/// `::before` and `::after` of an element inside the lines, or of the block
/// itself, which has no number here.
#[derive(Clone, Copy)]
enum Made {
    Before,
    After,
}

fn push_made(
    ps: &ComputedStyle,
    made: Made,
    owner: Option<NodeId>,
    available: i32,
    images: &ImageCache,
    viewport_w: i32,
    cache: &mut TextMeasureCache,
    out: &mut Vec<InlineFragment>,
) {
    if !super::block::is_floated(ps) {
        return push_generated_fragment(ps, available, images, viewport_w, cache, out);
    }
    let width = super::block::generated_outer_width(ps, available, images, viewport_w);
    let mut float = super::block::build_generated_item(ps, width, None, available, images, viewport_w);
    // See `floating`. Nothing in a float needs the shift.
    float.is_out_of_flow = true;
    float.text_node = owner;
    float.baseline_shift = made as i32;
    out.push(InlineFragment { width: 0, height: 0, drift: 0, layout_box: float, breaks_after: false });
}

/// `baseline_shift` of generated boxes that stand at an edge of their line.
/// They have no node that would tell.
const LINE_TOP: i32 = i32::MIN;
const LINE_BOTTOM: i32 = i32::MAX;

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
            line.baseline = if text.image_src.is_some() { text.height } else {
                super::font_metrics(text.font_size, text.custom_font_id, text.bold, text.italic).1
            };
            (text.x, text.y) = (0, 0);
            line.children.push(text);
            icon.children.push(line);
        }
        let height = (icon.height + icon.margin.top + icon.margin.bottom).max(0);
        icon.baseline_shift = match ps.vertical_align {
            VerticalAlign::Middle => font_size_px(ps) / 4 - height / 2,
            VerticalAlign::Top => LINE_TOP,
            VerticalAlign::Bottom => LINE_BOTTOM,
            _ => inline_shift(ps, Some(ps)),
        };
        let width = icon.width + icon.margin.left + icon.margin.right;
        icon.x += icon.margin.left;
        icon.y += icon.margin.top;
        out.push(InlineFragment { width, height, drift: 0, layout_box: icon, breaks_after: false });
        return;
    }
    // Generated blocks split the line like others.
    if super::block::generates_box(ps) && super::block::is_block_pseudo(ps) {
        if let Some(mut block) = super::block::build_pseudo_element_box(ps, available, images, viewport_w) {
            let width = block.width + block.margin.left + block.margin.right;
            let height = (block.height + block.margin.top + block.margin.bottom).max(0);
            block.x += block.margin.left;
            block.y += block.margin.top;
            block.box_type = BoxType::InlineBlock;
            out.push(InlineFragment { width, height, drift: 0, layout_box: block, breaks_after: true });
        }
        return;
    }
    let breaks = !matches!(ps.white_space, WhiteSpace::Normal | WhiteSpace::Nowrap);
    if breaks && ps.display != Display::None && ps.generated.content.as_deref().is_some_and(|text| text.contains('\n')) {
        for (index, part) in ps.generated.content.as_deref().unwrap_or_default().split('\n').enumerate() {
            if index > 0 {
                out.push(forced_break(ps));
            }
            // Only `pre` and `pre-wrap` keep the spaces around a break.
            let part = if ps.white_space == WhiteSpace::PreLine { part.trim_matches(' ') } else { part };
            let mut style = ps.clone();
            style.generated.content = Some(String::from(part));
            push_generated_fragment(&style, available, images, viewport_w, cache, out);
        }
        return;
    }
    // A space after another one, or at the start of the line, collapses.
    if matches!(ps.white_space, WhiteSpace::Normal | WhiteSpace::Nowrap)
        && out.last().is_none_or(|before| before.breaks_after || before.layout_box.text.as_deref() == Some(" "))
    {
        let text = ps.generated.content.as_deref().unwrap_or_default();
        let shown = text.trim_start_matches(' ');
        if !shown.is_empty() && shown.len() < text.len() {
            let mut style = ps.clone();
            style.generated.content = Some(String::from(shown));
            push_generated_fragment(&style, available, images, viewport_w, cache, out);
            return;
        }
    }
    let Some((width, height, font, left, right)) =
        generated_text_metrics(ps, available, Some(cache)) else { return };
    let size = ps.font_size;
    let mut text = LayoutBox::new_text(
        ps.generated.content.clone().unwrap_or_default(), size, is_bold(ps), is_italic(ps), ps.color,
    );
    text.x = left;
    super::block::apply_relative_offset(&mut text, ps, available, 0);
    text.width = width;
    text.custom_font_id = font;
    text.text_rtl = ps.direction == crate::style::Direction::Rtl;
    text.bg_color = ps.background_color;
    text.visibility_hidden = ps.visibility != Visibility::Visible;
    text.set_text_line(ps.text_line());
    text.text_shadows.clone_from(&ps.text_shadows);
    text.letter_spacing = ps.letter_spacing;
    text.height = height;
    text.baseline_shift = inline_shift(ps, Some(ps));
    out.push(InlineFragment {
        width: width + left + right,
        height: ps.line_height.max(0),
        drift: 0,
        layout_box: text,
        breaks_after: false,
    });
}

/// A line that only holds empty elements is no line (CSS 2, 9.4.2).
pub(super) fn is_blank_line(line: &LayoutBox) -> bool {
    line.height == 0 && matches!(line.box_type, BoxType::LineBox) && line.children.iter().all(|piece| {
        piece.width == 0 && piece.children.is_empty()
            && (is_edge(piece) || piece.inline_role == super::InlineRole::Anchor && piece.height == 0)
    })
}

/// The margin, border and padding at an end of an inline element. Spaces
/// collapse across them (CSS Text 3, section 4.1.1).
fn is_edge(piece: &LayoutBox) -> bool {
    piece.node_id.is_none() && piece.text.is_none() && piece.height == 0 && matches!(piece.box_type, BoxType::Inline)
}

/// Represents a single inline fragment before line-breaking.
pub(super) struct InlineFragment {
    pub(super) width: i32,
    /// What the exact width has more than `width`, in 1/256 of a pixel.
    pub(super) drift: i32,
    pub(super) height: i32,
    pub(super) layout_box: LayoutBox,
    pub(super) breaks_after: bool,
}

// Page-wide measurement cache.  Shared across every inline formatting context
// in a layout pass *and* across layout passes (relayout, progressive layout,
// scroll-driven layout upgrades) so that the same word is never re-shaped twice
// while the font registry is unchanged.  Sized for a whole document rather than
// a single paragraph.  Must stay a power of two (used as a mask).
const TEXT_MEASURE_CACHE_BUCKETS: usize = 8192;
// Tolerance for greedy line breaking. The width of the text and that of the
// box are both rounded to whole pixels, by up to half a pixel each. Anything
// beyond that is drawn past the edge of the box.
const INLINE_WRAP_EPSILON_PX: i32 = 1;
/// Boxes have whole pixels, so up to half a pixel may be missing from the space
/// for a line. In 1/256 of a pixel.
pub(super) const WRAP_TOLERANCE: i32 = FINE / 2;

struct TextMeasureCacheEntry {
    text: String,
    text_hash: u64,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    /// Width and height, and what rounding took from the width.
    size: (i32, i32, i32),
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
pub(super) struct InlineBox {
    node_id: NodeId,
    /// Range of fragments, including the edges at both ends.
    pub(super) start: usize,
    pub(super) end: usize,
    /// Nothing in it takes room. Scripts still ask where it is.
    empty: bool,
    /// Of the inline elements around it, as its box does not lie in theirs.
    opacity: i32,
}

pub(super) struct TextMeasureCache {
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
    /// Another one below has the remembered sizes.
    pub(super) fn is_nested(&self) -> bool {
        self.nested
    }

    pub(super) fn acquire() -> Self {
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
        font_size: FontSize,
        custom_font_id: u32,
        bold: bool,
        italic: bool,
    ) -> (i32, i32) {
        let (width, height, _) = self.measure_fine(text, font_size, custom_font_id, bold, italic);
        (width, height)
    }

    pub(super) fn measure_fine(
        &mut self,
        text: &str,
        font_size: FontSize,
        custom_font_id: u32,
        bold: bool,
        italic: bool,
    ) -> (i32, i32, i32) {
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

        let (fine, height) = measure_text_fine(text, font_size, custom_font_id, bold, italic);
        let width = whole_pixels(fine);
        let size = (width, height, fine - width * FINE);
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
    (bx.overflow_hidden, bx.clips_across) = style.cuts_off();
    bx.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    bx.opacity = style.opacity;
    set_rare!(bx, effects, backdrop_filter_blur, style.effects.backdrop_filter.blur_px);
    bx.color = style.color;
    bx.bg_color = if style.background_color_is_current {
        style.color
    } else {
        style.background_color
    };
    bx.font_size = style.font_size;
    bx.bold = is_bold(style);
    bx.italic = is_italic(style);
    bx.text_decoration = style.text_decoration;
    bx.padding.left = style.padding_left.max(0);
    bx.padding.right = style.padding_right.max(0);
    bx.padding.top = style.padding_top.max(0);
    bx.padding.bottom = style.padding_bottom.max(0);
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
    bx.set_outline(style);
    bx.box_shadows = style.effects.box_shadows.clone();
    bx.text_shadows = style.text_shadows.clone();
    bx.set_image_layers(style, style);
    set_rare!(bx, effects, filter, style.effects.filter.clone());
    set_rare!(bx, effects, clip_path, style.effects.clip_path.clone());
    set_rare!(bx, effects, clip_rect, style.effects.clip_rect);
    set_rare!(bx, effects, border_image, style.effects.border_image.clone());
    if let Some(ref family) = style.font_family {
        if let Some(wf_id) = crate::lookup_web_font_variant(family, style.font_cut(), bx.italic) {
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
    font_size: FontSize,
    ascent: i32,
    descent: i32,
    /// Extent of the line above and below the baseline.
    above: i32,
    below: i32,
}

impl Strut {
    fn new(style: Option<&ComputedStyle>, line_height: i32) -> Self {
        let (font_size, height, ascent) = style.map_or((FontSize::MEDIUM, 19, 15), |style| {
            let (bold, italic) = (is_bold(style), is_italic(style));
            let font = style.font_family.as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic))
                .unwrap_or(0);
            let size = style.font_size;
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

/// The baseline that table layout has found, which is that of the first row.
fn table_baseline(bx: &LayoutBox) -> Option<i32> {
    (bx.baseline > 0 && !matches!(bx.box_type, BoxType::LineBox)).then_some(bx.baseline)
}

/// Baseline of the first line in a block, from its top border edge.
pub(crate) fn first_baseline(bx: &LayoutBox) -> Option<i32> {
    if let Some(baseline) = table_baseline(bx) {
        return Some(baseline);
    }
    bx.children.iter().filter(|child| !child.is_out_of_flow).find_map(|child| {
        if matches!(child.box_type, BoxType::LineBox) {
            return (child.height > 0).then_some(child.y + child.baseline);
        }
        first_baseline(child).map(|baseline| child.y + baseline)
    })
}

/// Baseline of the last line in a block, from its top border edge.
fn last_baseline(bx: &LayoutBox) -> Option<i32> {
    if let Some(baseline) = table_baseline(bx) {
        return Some(baseline);
    }
    bx.children.iter().rev().filter(|child| !child.is_out_of_flow).find_map(|child| {
        if matches!(child.box_type, BoxType::LineBox) {
            return (child.height > 0).then_some(child.y + child.baseline);
        }
        last_baseline(child).map(|baseline| child.y + baseline)
    })
}

/// Baseline of a flex or grid container: that of its first item, whose lower
/// edge counts without text (CSS Flexible Box Layout, section 8.5).
fn items_baseline(bx: &LayoutBox) -> Option<i32> {
    let item = bx.children.iter().find(|child| !child.is_out_of_flow)?;
    Some(item.y + first_baseline(item).unwrap_or(item.height))
}

/// Set the height of a line and the vertical position of its fragments.
/// `advances` has the height that each fragment takes in the line.
fn finish_line(line: &mut LayoutBox, advances: &mut Vec<i32>, line_h: i32, strut: &Strut, styles: &[ComputedStyle]) {
    trim_trailing_collapsible_spaces(line);
    // Lines consisting entirely of zero-height content, such as collapsed
    // overflow:hidden blocks, stay empty.
    // An inline block makes a line of the usual height, whatever its own size
    // (CSS 2, section 9.4.2).
    let atomic = |child: &LayoutBox| !child.is_out_of_flow && matches!(child.box_type, BoxType::InlineBlock)
        && child.node_id.and_then(|id| styles.get(id)).is_none_or(|style|
            matches!(style.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid));
    if line_h <= 0 && !line.children.iter().any(atomic) {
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
        let align = match child.baseline_shift {
            LINE_TOP => Some(VerticalAlign::Top),
            LINE_BOTTOM => Some(VerticalAlign::Bottom),
            _ => child.node_id.filter(|_| atomic).and_then(|id| styles.get(id)).map(|style| style.vertical_align),
        };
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
                Some(VerticalAlign::Middle) => advance / 2 + strut.font_size.px() / 4,
                Some(VerticalAlign::TextTop) => strut.ascent,
                Some(VerticalAlign::TextBottom) => advance - strut.descent,
                align => {
                    let baseline = if child.form_field.is_some() {
                        control_baseline(child)
                    } else if matches!(child.box_type, BoxType::InlineBlock) {
                        let items = child.node_id.and_then(|id| styles.get(id))
                            .is_some_and(|style| matches!(style.display, Display::InlineFlex | Display::InlineGrid));
                        // Clipped content only counts here (CSS 2, section 10.8.1).
                        if items {
                            items_baseline(child).map(|baseline| baseline.min(child.height))
                        } else {
                            last_baseline(child).filter(|_| !child.overflow_hidden)
                        }.map(|baseline| child.margin.top + baseline)
                    } else {
                        None
                    };
                    baseline.unwrap_or(advance) + match align {
                        Some(VerticalAlign::Sub) => -(strut.font_size.px() / 5),
                        Some(VerticalAlign::Super) => strut.font_size.px() / 3,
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
            None if child.baseline_shift == LINE_BOTTOM || child.node_id.and_then(|id| styles.get(id))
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
        Some(Checkbox | Radio) => Some(bx.margin.top + bx.height),
        Some(TextInput | Password | Submit | ButtonEl | Reset | File | Number | Date | Time | DatetimeLocal
            | Month | Week) | Some(Select) if bx.form.size <= 1 => {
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
        None,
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
    marker: Option<LayoutBox>,
    before_ps: Option<&ComputedStyle>,
    after_ps: Option<&ComputedStyle>,
    mut beside: Option<&mut super::LineSpace>,
    block: Option<&ComputedStyle>,
) -> Vec<LayoutBox> {
    // Generated content alone has no child that leads to its block.
    let block = child_ids.first().and_then(|&id| pseudo.flat.slots.box_parent(dom, styles, id)).and_then(|id| styles.get(id)).or(block);
    // Initial text-align is start. An explicit physical left still means left.
    let text_align = if text_align == TextAlignVal::Left
        && block.is_some_and(|s| !s.text_align_set && s.direction == crate::style::Direction::Rtl)
    {
        TextAlignVal::Right
    } else {
        text_align
    };
    let text_indent = block.map_or(0, |block| {
        block.text_indent.saturating_add(percent_of(available_width.max(0), block.text_indent_pct))
    });

    // 1. Flatten all inline children into fragments.
    let mut text_measure_cache = TextMeasureCache::acquire();
    let mut fragments = core::mem::take(&mut text_measure_cache.scratch);

    if let Some(marker) = marker {
        fragments.push(InlineFragment { width: marker.width, height: marker.height, drift: 0, layout_box: marker, breaks_after: false });
    }
    if let Some(ps) = before_ps {
        push_made(ps, Made::Before, None, available_width, images, viewport_w, &mut text_measure_cache, &mut fragments);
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
        push_made(ps, Made::After, None, available_width, images, viewport_w, &mut text_measure_cache, &mut fragments);
    }

    // 2. Break fragments into lines.
    let mut lines: Vec<LayoutBox> = Vec::new();
    let strut = Strut::new(
        block.or(before_ps).or(after_ps),
        line_height,
    );
    let least_h = (strut.above + strut.below).max(1);
    let next_y = |lines: &[LayoutBox]| lines.iter().map(|line| line.y + line.height).sum::<i32>();
    // Floats that did not fit beside a line stand below it.
    let mut waiting: Vec<(LayoutBox, &ComputedStyle)> = Vec::new();
    let place_waiting = |waiting: &mut Vec<(LayoutBox, &ComputedStyle)>, lines: &[LayoutBox], beside: &mut Option<&mut super::LineSpace>| {
        if let Some(beside) = beside {
            for (float, style) in waiting.drain(..) {
                beside.place(float, style, next_y(lines), start_x);
            }
        }
    };
    let new_line = |lines: &[LayoutBox], beside: &Option<&mut super::LineSpace>| {
        let mut line = LayoutBox::new(None, BoxType::LineBox);
        (line.x, line.width) = (start_x, available_width);
        if let Some(beside) = beside {
            let (x, width) = beside.at(next_y(lines), least_h);
            (line.x, line.width) = (start_x + x, width);
        }
        // Lines of one text hold about as many words as the one before.
        if let Some(last) = lines.last().filter(|last| last.children.len() > 4) {
            line.children.reserve(last.children.len() + 2);
        }
        line
    };
    let mut line = new_line(&lines, &beside);
    let mut advances: Vec<i32> = Vec::new();
    // Apply text-indent to the first line
    let mut line_x = text_indent;
    // The same place in 1/256 of a pixel. Boxes stand on whole pixels.
    let mut line_fine = text_indent * FINE;
    let mut line_h: i32 = 0;
    let first_line_width = line.width - line_x;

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
    let mut boxes = core::mem::take(&mut text_measure_cache.boxes);
    let leading = core::mem::take(&mut text_measure_cache.leading);
    let trailing = core::mem::take(&mut text_measure_cache.trailing);
    // Which fragment each child of a line came from.
    let mut origins: Vec<Vec<usize>> = Vec::new();
    let mut origin: Vec<usize> = Vec::new();
    let mut starts: Vec<i32> = Vec::new();
    let mut can_break = break_opportunities(dom, &pseudo.flat.slots, &fragments, &leading, &trailing, styles);
    let at_need = super::long_words::split(
        &mut fragments, &mut can_break, &mut boxes, styles, available_width, &mut text_measure_cache);
    let balanced = child_ids.first().and_then(|&id| pseudo.flat.slots.box_parent(dom, styles, id)).and_then(|id| styles.get(id))
        .filter(|style| style.balances_lines && beside.as_ref().is_none_or(|beside| beside.is_free()))
        .and_then(|_| balanced_width(&fragments, &can_break, text_indent, available_width));
    // Lines that end with a forced break.
    let mut closing: Vec<usize> = Vec::new();
    for (frag_index, frag) in fragments.drain(..).enumerate() {
        let (mut fw, mut fh) = (frag.width, frag.height);
        let mut frag = frag;
        let bx = &frag.layout_box;
        let style = if bx.is_out_of_flow && bx.node_id.is_none() && bx.text_node.is_none() {
            if bx.baseline_shift == Made::After as i32 { after_ps } else { before_ps }
        } else {
            floating(bx, styles, pseudo)
        };
        if let Some(style) = style {
            let float = &mut frag.layout_box;
            if float.node_id.is_none() {
                float.text_node = None;
                float.baseline_shift = 0;
            }
            float.is_out_of_flow = false;
            fw = float.width + float.margin.left + float.margin.right;
            fh = float.height + float.margin.top + float.margin.bottom;
            if let Some(beside) = beside.as_deref_mut() {
                // Beside what the line holds so far, or else below it.
                let y = next_y(&lines) + line.y;
                let space = line.children.last().filter(|child| child.text.as_deref() == Some(" "));
                let used = line_x - space.map_or(0, |space| space.width);
                if !waiting.is_empty() || !line.children.is_empty() && used + fw > line.width {
                    waiting.push((frag.layout_box, style));
                    continue;
                }
                beside.place(frag.layout_box, style, y, start_x);
                let (x, width) = beside.at(y, least_h);
                (line.x, line.width) = (start_x + x, width);
                continue;
            }
        }
        let is_collapsible_space = matches!(frag.layout_box.text.as_deref(), Some(" "));

        // CSS 2.1 §9.2.1.1: a block nested in an inline splits the run
        // even if its specified width fits beside the preceding content.
        let interrupts_flow =
            frag.breaks_after && matches!(frag.layout_box.box_type, BoxType::InlineBlock);
        if interrupts_flow && !line.children.is_empty() {
            finish_line(&mut line, &mut advances, line_h, &strut, styles);
            origins.push(core::mem::take(&mut origin));
            starts.clear();
            lines.push(line);
            place_waiting(&mut waiting, &lines, &mut beside);
            line = new_line(&lines, &beside);
            (line_x, line_fine) = (0, 0);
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
            place_waiting(&mut waiting, &lines, &mut beside);
            line = new_line(&lines, &beside);
            (line_x, line_fine) = (0, 0);
            continue;
        }

        // Collapsed whitespace must not generate visible advance at the start
        // of a line. This keeps line layout aligned with CSS whitespace
        // collapsing and prevents shrink-to-fit width mismatches.
        if is_collapsible_space
            && line.children.iter().rev().find(|child| !child.is_out_of_flow && !is_edge(child))
                .is_none_or(|child| child.text.as_deref() == Some(" "))
        {
            continue;
        }

        // Check if we need to wrap. The line ends at the last opportunity
        // before the overflow; without one it stays as long as it is.
        if line_x > 0
            && line_fine + fw * FINE + frag.drift > balanced.unwrap_or(line.width) * FINE + WRAP_TOLERANCE
            && !line.children.is_empty()
            // A forced break ends the line it stands on, however long.
            && !(frag.breaks_after && fw == 0)
            // A space hangs over the end. What comes after it moves on.
            && !is_collapsible_space
        {
            let keep = if can_break[frag_index] {
                Some(origin.len())
            } else {
                (1..origin.len()).rev().find(|&at| can_break[origin[at]])
            }.or_else(|| if *at_need.get(frag_index)? {
                Some(origin.len())
            } else {
                (1..origin.len()).rev().find(|&at| at_need[origin[at]])
            });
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
                place_waiting(&mut waiting, &lines, &mut beside);
                line = new_line(&lines, &beside);
                line_h = height(&moved, &moved_advances);
                // No text-indent on subsequent lines
                let first = moved_starts.first().copied().unwrap_or(line_fine);
                let shift = whole_pixels(first);
                line_fine -= first;
                line_x = whole_pixels(line_fine);
                starts.clear();
                starts.extend(moved_starts.iter().map(|x| x - first));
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

        // A line whose first word does not fit moves below the float.
        if let Some(beside) = beside.as_ref().filter(|_| line_x + fw > line.width + INLINE_WRAP_EPSILON_PX) {
            let whole = line.children.is_empty()
                || !can_break[frag_index] && !(1..origin.len()).any(|at| can_break[origin[at]]);
            if whole {
                let from = next_y(&lines);
                let y = beside.below(from + line.y, least_h, line_x + fw - INLINE_WRAP_EPSILON_PX);
                let (x, width) = beside.at(y, least_h);
                line.y = y - from;
                (line.x, line.width) = (start_x + x, width);
            }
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

        starts.push(line_fine);
        line_fine += fw * FINE + frag.drift;
        let end = whole_pixels(line_fine);
        // Runs of text touch each other wherever rounding puts them.
        if frag.drift != 0 && child.text.is_some() && child.width == fw {
            child.width = end - line_x;
        }
        line_x = end;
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
            closing.push(lines.len());
            lines.push(line);
            origins.push(core::mem::take(&mut origin));
            starts.clear();
            place_waiting(&mut waiting, &lines, &mut beside);
            line = new_line(&lines, &beside);
            (line_x, line_fine) = (0, 0);
            line_h = 0;
        }
    }

    // Return only empty, bounded scratch storage to this thread. Nested
    // formatting contexts own separate vectors and cannot alias this one.
    if fragments.capacity() * core::mem::size_of::<InlineFragment>() <= 1024 * 1024 {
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
    place_waiting(&mut waiting, &lines, &mut beside);

    let ellipsis = child_ids.first()
        .and_then(|&id| pseudo.flat.slots.box_parent(dom, styles, id))
        .and_then(|id| styles.get(id))
        .is_some_and(|style| style.text_overflow == crate::style::TextOverflowVal::Ellipsis
            && !matches!(style.overflow_x, OverflowVal::Visible)
            && matches!(style.display, Display::Block | Display::InlineBlock | Display::FlowRoot
                | Display::ListItem | Display::TableCell));
    if ellipsis {
        for line in lines.iter_mut().filter(|line| matches!(line.box_type, BoxType::LineBox)) {
            if line.children.iter().any(|child| !child.is_out_of_flow
                && child.x + child.width > line.width + INLINE_WRAP_EPSILON_PX)
            {
                let width = line.width;
                ellipsize_line(line, width, &mut text_measure_cache);
            }
        }
    }

    // Clamp before alignment and flex measurement, so hidden lines do not
    // displace centered labels or leave interactive fragments behind.
    if let Some(limit) = child_ids.first()
        .and_then(|&id| pseudo.flat.slots.box_parent(dom, styles, id))
        .and_then(|p| styles.get(p))
        .filter(|s| !s.legacy_clamp || (s.legacy_box && s.legacy_vertical))
        .and_then(|s| s.line_clamp)
    {
        if lines.len() > limit && lines.iter().all(|l| matches!(l.box_type, BoxType::LineBox)) {
            lines.truncate(limit);
            if let Some(last) = lines.last_mut() {
                let width = last.width;
                ellipsize_line(last, width, &mut text_measure_cache);
            }
        }
    }

    // 3. Apply text-align: shift children within each line box.
    if text_align == TextAlignVal::Justify {
        // Text also ends before a block.
        closing.extend((0..lines.len()).filter(|&at| lines.get(at + 1).is_none_or(|next| !matches!(next.box_type, BoxType::LineBox))));
    }
    if text_align != TextAlignVal::Left {
        for (line_idx, ln) in lines.iter_mut().enumerate() {
            if !matches!(ln.box_type, BoxType::LineBox) {
                continue;
            }
            // Calculate used width of content in this line.
            let used = ln.children.last().map(|c| c.x + c.width + c.margin.right).unwrap_or(0);
            let free = ln.width - used;
            if free > 0 {
                match text_align {
                    TextAlignVal::Justify => {
                        // Justify: distribute extra space between words.
                        // The last line of a paragraph and one before a
                        // forced break stay as they are (CSS Text 6.3).
                        if !closing.contains(&line_idx) && ln.children.len() > 1 {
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

    // Inline decorations and positioned descendants need the visual edges.
    bidi::position(&mut lines, block.is_some_and(|s| s.direction == crate::style::Direction::Rtl));
    annotate_text_clip_gradient_runs(&mut lines);
    place_below_text(&mut lines, styles);
    if !boxes.is_empty() {
        anchor_positioned(&mut lines, &origins, &boxes, styles, pseudo);
        for (line, origin) in lines.iter_mut().zip(&origins) {
            insert_inline_boxes(line, origin, &boxes, styles);
        }
    }
    for line in lines.iter_mut().filter(|line| matches!(line.box_type, BoxType::LineBox)) {
        super::runs::join(line, styles);
    }

    lines
}

/// Scripts ask for the place of an element, so padding is reason enough for a box.
fn has_inline_box(style: &ComputedStyle) -> bool {
    let padded = style.padding_left > 0 || style.padding_right > 0 || style.padding_top > 0 || style.padding_bottom > 0;
    paints_inline_box(style) || padded && style.backdrop.background_clip != crate::style::BackgroundClipVal::Text
}

/// Backgrounds clipped to the text stay with the text.

fn paints_inline_box(style: &ComputedStyle) -> bool {
    style.backdrop.background_clip != crate::style::BackgroundClipVal::Text
        && (style.background_color != 0
            || style.background_color_is_current
            || !matches!(style.backdrop.background_image, crate::style::BackgroundImageVal::None)
            || style.has_images()
            || !style.effects.box_shadows.is_empty()
            || (style.effects.outline_width > 0 && style.effects.outline_style != crate::style::BorderStyleVal::None)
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
    let size = style.font_size;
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

/// Pictures and boxes of generated content belong to the element they are in.
fn has_decoration(pseudo: &PseudoStyles, id: NodeId) -> bool {
    [&pseudo.before, &pseudo.after].iter().any(|made| {
        made.get(id).and_then(|made| made.as_deref())
            .is_some_and(|ps| super::block::is_inline_decoration(ps) && !super::block::is_floated(ps))
    })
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
        if !holds && !inline_box.empty && !has_positioned_pseudo(pseudo, inline_box.node_id) && !has_decoration(pseudo, inline_box.node_id) {
            continue;
        }
        let mut anchor: Option<(usize, LayoutBox)> = None;
        // Distance of each line from the first one of the element.
        let mut down = 0;
        for index in 0..lines.len().min(origins.len()) {
            if let Some((mut part, _, _)) = inline_part(&lines[index], &origins[index], inline_box, style) {
                if inline_box.empty && lines[index].height == 0 {
                    (part.y, part.height) = (0, 0);
                }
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
                        // Its last line can end left of where the first one starts.
                        bx.static_position_x = Some(part.x + part.width - bx.x);
                        bx.static_position_y = Some(down + part.y - bx.y);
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
    // Elements painted as a layer take their content along, or their own
    // background would cover it.
    let mut layers: Vec<(core::ops::Range<usize>, i32, bool)> = Vec::new();
    for inline_box in boxes {
        let style = &styles[inline_box.node_id];
        if !has_inline_box(style) {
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
        // A single picture lies on one of the parts only.
        if !(first && last) && bx.background.repeat == crate::style::BackgroundRepeatVal::NoRepeat
            && matches!(bx.background.image, crate::style::BackgroundImageVal::Url(_))
        {
            let at_end = bx.background.position_x_is_percent && bx.background.position_x >= 5000;
            if !(if at_end { last } else { first }) {
                set_rare!(bx, background, image, crate::style::BackgroundImageVal::None);
            }
        }
        bx.text_shadows.clear();
        bx.opacity = (bx.opacity.clamp(0, 255) * inline_box.opacity + 127) / 255;
        bx.inline_role = super::InlineRole::Part;
        if style.position != Position::Static {
            (bx.z_index, bx.z_index_auto) = (style.z_index, style.z_index_auto);
        }
        if bx.is_layer() {
            layers.push((inline_box.start..inline_box.end, bx.z_index, bx.z_index_auto));
        } else if let Some((_, z_index, auto)) = layers.iter().rev().find(|(range, ..)| range.contains(&inline_box.start)) {
            (bx.is_positioned, bx.z_index, bx.z_index_auto) = (true, *z_index, *auto);
        }
        made.push(bx);
    }
    if !layers.is_empty() {
        for (child, index) in line.children.iter_mut().zip(origin).filter(|(child, _)| !child.is_layer()) {
            if let Some((_, z_index, auto)) = layers.iter().rev().find(|(range, ..)| range.contains(index)) {
                (child.is_positioned, child.z_index, child.z_index_auto) = (true, *z_index, *auto);
            }
        }
    }
    if !made.is_empty() {
        line.children.splice(0..0, made);
    }
}

/// Whether a line may end before each fragment (CSS Text 3, section 5).
/// The least width that gives as many lines as the whole width, for
/// `text-wrap: balance` (CSS Text 4, section 6.3). None if it changes nothing.
fn balanced_width(fragments: &[InlineFragment], can_break: &[bool], indent: i32, whole: i32) -> Option<i32> {
    // Other browsers balance short texts only, too.
    const MOST_LINES: usize = 6;
    if fragments.len() > 400 || fragments.iter().any(|f| f.breaks_after || f.layout_box.is_out_of_flow) {
        return None;
    }
    // Number of lines, None if something sticks out.
    let count = |width: i32| {
        let limit = width * FINE + WRAP_TOLERANCE;
        let (mut lines, mut x, mut since) = (1usize, indent * FINE, None);
        for (fragment, &can_break) in fragments.iter().zip(can_break) {
            let space = fragment.layout_box.text.as_deref() == Some(" ");
            let advance = fragment.width * FINE + fragment.drift;
            if can_break {
                since = Some(x);
            }
            if x > 0 && x + advance > limit {
                x -= since.take()?;
                lines += 1;
            }
            if !(space && x == 0) {
                x += advance;
            }
            if !space && x > limit {
                return None;
            }
        }
        Some(lines)
    };
    let lines = count(whole).filter(|lines| (2..=MOST_LINES).contains(lines))?;
    let (mut low, mut high) = (whole / lines as i32 / 2, whole);
    while low < high {
        let middle = (low + high) / 2;
        if count(middle) == Some(lines) { high = middle } else { low = middle + 1 }
    }
    (high < whole).then_some(high)
}

fn break_opportunities(
    dom: &Dom,
    slots: &super::flat::Slots,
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
    // Between two boxes, the element around them decides.
    let wraps_around = |fragment: &InlineFragment| {
        fragment.layout_box.node_id.and_then(|id| slots.style_parent(dom, id)).and_then(|id| styles.get(id))
            .is_none_or(|style| !matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre))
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
                (None, None) => wraps_around(before) || wraps_around(fragment),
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
        && matches!(bx.background.clip, crate::style::BackgroundClipVal::Text)
        && matches!(
            bx.background.image,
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

            let bg = line.children[i].background.image.clone();
            let mut min_x = line.children[i].x;
            let mut max_x = line.children[i].x + line.children[i].width;
            let mut end = i + 1;

            while end < line.children.len()
                && is_text_clip_linear_gradient(&line.children[end])
                && line.children[end].background.image == bg
            {
                min_x = min_x.min(line.children[end].x);
                max_x = max_x.max(line.children[end].x + line.children[end].width);
                end += 1;
            }

            let run_width = (max_x - min_x).max(1);
            for child in &mut line.children[i..end] {
                set_rare!(child, background, text_origin_x, min_x);
                set_rare!(child, background, text_width, run_width);
            }

            i = end;
        }
    }
}

/// Recursively collect inline fragments from a node and its inline children.
/// The style of a float that waits for its place.
fn floating<'a>(bx: &LayoutBox, styles: &'a [ComputedStyle], pseudo: &'a PseudoStyles) -> Option<&'a ComputedStyle> {
    if bx.is_out_of_flow && bx.node_id.is_none() {
        let id = bx.text_node?;
        let made = if bx.baseline_shift == Made::After as i32 { &pseudo.after } else { &pseudo.before };
        return pseudo.letters.floating(id)
            .or_else(|| made.get(id)?.as_deref().filter(|ps| super::block::is_floated(ps)));
    }
    let style = styles.get(bx.node_id.filter(|_| bx.is_out_of_flow)?)?;
    (style.float != FloatVal::None && !matches!(style.position, Position::Absolute | Position::Fixed)).then_some(style)
}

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
        let stretched = anchored(style.left_offset, style.mixed.left_calc) && anchored(style.right_offset, style.mixed.right_calc);
        let auto = style.width.is_none() && style.width_pct.is_none() && style.mixed.width_calc.is_none();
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
            drift: 0,
            layout_box: oof_box,
            breaks_after: false,
        });
        return;
    }

    if style.float != FloatVal::None && matches!(node.node_type, NodeType::Element { .. }) {
        let mut float = super::build_fitting(
            dom, styles, pseudo, node_id, available_width, images, viewport_w, parent_height,
        );
        // Takes no part in the line, see `floating`.
        float.is_out_of_flow = true;
        out.push(InlineFragment { width: 0, height: 0, drift: 0, layout_box: float, breaks_after: false });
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

            let mut text = text.as_str();
            if let Some((letter, rest)) = pseudo.letters.split(node_id, text) {
                text = rest;
                if letter.float == FloatVal::None {
                    push_generated_fragment(letter, available_width, images, viewport_w, text_measure_cache, out);
                } else {
                    let width = super::block::generated_outer_width(letter, available_width, images, viewport_w);
                    let mut float = super::block::build_generated_item(letter, width, None, available_width, images, viewport_w);
                    // See `floating`.
                    float.is_out_of_flow = true;
                    float.text_node = Some(node_id);
                    out.push(InlineFragment { width: 0, height: 0, drift: 0, layout_box: float, breaks_after: false });
                }
            }

            let fs = style.font_size;
            let bold = is_bold(style);
            let italic = is_italic(style);
            let color = style.color;
            let link = inherited_link(dom, node_id);
            let deco = style.text_line();

            // Apply text-transform
            let transformed = if style.text_transform != TextTransform::None {
                alloc::borrow::Cow::Owned(apply_text_transform(text, style.text_transform))
            } else {
                alloc::borrow::Cow::Borrowed(text)
            };

            let custom_font_id = style
                .font_family
                .as_ref()
                .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic))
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
                        style.white_space != WhiteSpace::Nowrap,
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
            let advance = pseudo.flat.slots
                .style_parent(dom, node_id)
                .and_then(|id| styles.get(id))
                .map_or(style.line_height, |parent| parent.line_height)
                .max(0);
            for frag in &mut out[start_idx..] {
                frag.layout_box.text_node = Some(node_id);
                frag.layout_box.text_rtl = style.direction == crate::style::Direction::Rtl;
                frag.layout_box.text_shadows.clone_from(&style.text_shadows);
                frag.layout_box.pointer_events_none = style.visibility != Visibility::Visible
                    || matches!(style.pointer_events, crate::style::PointerEventsVal::None);
                if let Some(text) = frag.layout_box.text.as_deref().filter(|_| style.letter_spacing != 0) {
                    let exact = frag.drift + super::letter_spacing_fine(style.letter_spacing, text);
                    let extent = whole_pixels(exact);
                    frag.layout_box.letter_spacing = style.letter_spacing;
                    frag.drift = exact - extent * FINE;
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
            let mut paint_ancestor = pseudo.flat.slots.parent(dom, node_id);
            while let Some(parent_id) = paint_ancestor {
                if let Some(parent_style) = styles.get(parent_id) {
                    if matches!(
                        parent_style.backdrop.background_clip,
                        crate::style::BackgroundClipVal::Text
                    ) {
                        for frag in &mut out[start_idx..] {
                            set_rare!(frag.layout_box, background, clip, parent_style.backdrop.background_clip);
                            frag.layout_box.background.image =
                                parent_style.backdrop.background_image.clone();
                            if frag.layout_box.bg_color == 0 {
                                frag.layout_box.bg_color = parent_style.background_color;
                            }
                        }
                        break;
                    }
                }
                paint_ancestor = pseudo.flat.slots.parent(dom, parent_id);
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
                brk.font_size = style.font_size;
                // An empty text run keeps the line on the baseline of its font.
                brk.text = Some(String::new());
                brk.visibility_hidden =
                    matches!(style.visibility, Visibility::Hidden | Visibility::Collapse);
                out.push(InlineFragment {
                    width: 0,
                    // A forced break generates a line even without text.
                    // Use the CSS advance so line-height:0 stays collapsed.
                    height: style.line_height.max(0),
                    drift: 0,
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
                let around = super::replaced::Surroundings {
                    width: Some(available_width),
                    height: parent_height,
                    edges: (horizontal_non_content, vertical_non_content),
                };
                let natural = super::natural_size(dom, node_id, images, None, style);
                let (content_w, content_h) = super::replaced::used_size(style, natural, around);
                frame.width = content_w + horizontal_non_content;
                frame.height = content_h + vertical_non_content;
                frame.image_src = Some(match *tag {
                    Tag::Canvas => crate::canvas_snapshot_key(node_id),
                    Tag::Video => super::video_picture(dom, node_id, images),
                    _ => crate::iframe_snapshot_key(node_id),
                });
                frame.image_width = Some(content_w);
                frame.image_height = Some(content_h);
                set_rare!(frame, effects, object_fit, style.effects.object_fit);
                out.push(InlineFragment {
                    width: frame.width + frame.margin.left + frame.margin.right,
                    height: frame.height + frame.margin.top + frame.margin.bottom,
                    drift: 0,
                    layout_box: frame,
                    breaks_after: false,
                });
                return;
            }

            // Handle inline <img> — use available_width instead of hardcoded 300
            if matches!(*tag, Tag::Img | Tag::Svg) || dom.has_tag_name(node_id, "a-img") || style.generated.content_url.is_some() {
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
                let around = super::replaced::Surroundings {
                    width: Some(available_width),
                    height: parent_height,
                    edges: (
                        img.padding.left + img.padding.right + horizontal_border,
                        img.padding.top + img.padding.bottom + vertical_border,
                    ),
                };
                let natural = super::natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
                let (content_w, content_h) = super::replaced::used_size(style, natural, around);
                img.image_src = if *tag == Tag::Svg {
                    Some(super::svg_inline_key(node_id))
                } else {
                    style.generated.content_url.clone().or_else(|| dom.image_url(node_id))
                };
                img.image_width = Some(content_w);
                img.image_height = Some(content_h);
                set_rare!(img, effects, object_fit, style.effects.object_fit);
                set_rare!(img, effects, object_position_x, style.effects.object_position_x);
                set_rare!(img, effects, object_position_x_is_percent, style.effects.object_position_x_is_percent);
                set_rare!(img, effects, object_position_y, style.effects.object_position_y);
                set_rare!(img, effects, object_position_y_is_percent, style.effects.object_position_y_is_percent);
                img.width = content_w + img.padding.left + img.padding.right + horizontal_border;
                img.height = content_h + img.padding.top + img.padding.bottom + vertical_border;
                let (frag_w, frag_h) = inline_replaced_fragment_metrics(&img);
                let block = matches!(
                    style.display,
                    Display::Block | Display::FlowRoot | Display::Flex | Display::Grid | Display::ListItem
                );
                if block {
                    img.box_type = BoxType::InlineBlock;
                    let free = (available_width - frag_w).max(0);
                    img.x += match (style.margin_left_auto, style.margin_right_auto) {
                        (true, true) => free / 2,
                        (true, false) => free,
                        _ => 0,
                    };
                }
                out.push(InlineFragment {
                    width: frag_w,
                    height: frag_h,
                    drift: 0,
                    layout_box: img,
                    breaks_after: block,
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
                block_box.box_type = BoxType::InlineBlock;
                block_box.x = block_box.margin.left;
                block_box.y = block_box.margin.top;
                out.push(InlineFragment {
                    width: w,
                    height: h,
                    drift: 0,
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
                let mut block_box = super::build_fitting(
                    dom, styles, pseudo, node_id, available_width, images, viewport_w, parent_height,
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
                    drift: 0,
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
                        drift: 0,
                        layout_box: LayoutBox::new(None, BoxType::Inline),
                        breaks_after: false,
                    });
                }
            };
            let own_box = (has_inline_box(style) || style.position != Position::Static
                || has_positioned_pseudo(pseudo, node_id) || has_decoration(pseudo, node_id)).then(|| text_measure_cache.boxes.len());
            edge(ml, true, out, text_measure_cache);
            let (at, begin) = (text_measure_cache.boxes.len(), out.len());
            if own_box.is_some() {
                let start = out.len();
                text_measure_cache.boxes.push(InlineBox { node_id, start, end: start, empty: false, opacity: 255 });
            }
            edge(style.border_left.width.max(0) + pl, true, out, text_measure_cache);

            if let Some(ps) = pseudo.before.get(node_id).and_then(|p| p.as_deref()) {
                push_made(ps, Made::Before, Some(node_id), available_width, images, viewport_w, text_measure_cache, out);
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
                    drift: 0,
                    layout_box: continuation,
                    breaks_after: false,
                });
            }

            if let Some(ps) = pseudo.after.get(node_id).and_then(|p| p.as_deref()) {
                push_made(ps, Made::After, Some(node_id), available_width, images, viewport_w, text_measure_cache, out);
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
                        drift: 0,
                        layout_box: LayoutBox::new(None, BoxType::Inline),
                        breaks_after: false,
                    });
                }
                text_measure_cache.boxes[index].end = out.len();
            } else if out[begin..].iter().all(|piece| piece.width == 0 && is_edge(&piece.layout_box)) {
                if out.len() == begin {
                    out.push(InlineFragment {
                        width: 0,
                        height: 0,
                        drift: 0,
                        layout_box: LayoutBox::new(None, BoxType::Inline),
                        breaks_after: false,
                    });
                }
                text_measure_cache.boxes.insert(at, InlineBox { node_id, start: begin, end: out.len(), empty: true, opacity: 255 });
            }
            edge(mr, false, out, text_measure_cache);

            if style.opacity < 255 {
                let under = |own: i32| (own.clamp(0, 255) * style.opacity.max(0) + 127) / 255;
                for frag in &mut out[begin..] {
                    frag.layout_box.opacity = under(frag.layout_box.opacity);
                }
                for inner in text_measure_cache.boxes[at..].iter_mut().filter(|inner| inner.node_id != node_id) {
                    inner.opacity = under(inner.opacity);
                }
            }

            let shift = inline_shift(style, pseudo.flat.slots.style_parent(dom, node_id).and_then(|id| styles.get(id)));
            if shift != 0 {
                for frag in out.iter_mut().skip(fragment_start) {
                    let own = &mut frag.layout_box.baseline_shift;
                    if !matches!(*own, LINE_TOP | LINE_BOTTOM) {
                        *own += shift;
                    }
                }
            }

            if style.position == Position::Relative {
                let dx = {
                    let left =
                        resolve_inset(style.left_offset, style.mixed.left_calc, available_width, true);
                    let right =
                        resolve_inset(style.right_offset, style.mixed.right_calc, available_width, true);
                    left.unwrap_or_else(|| right.map(|v| -v).unwrap_or(0))
                };
                let dy = {
                    // The lines decide the height of the block, so a share of
                    // it counts as `auto` (CSS Positioned Layout, 3.4).
                    let top = resolve_inset(style.top, style.mixed.top_calc, 0, false);
                    let bottom = resolve_inset(style.bottom_offset, style.mixed.bottom_calc, 0, false);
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
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: crate::style::TextLine,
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
    // Spaces at the ends stay apart from the text, as they vanish at the
    // edges of a line and next to other spaces.
    let words = collapsed.trim_matches(' ');
    let start = if words.is_empty() { 0 } else { collapsed.len() - collapsed.trim_start_matches(' ').len() };
    for part in [&collapsed[..start], words, &collapsed[start + words.len()..]] {
        if part.is_empty() {
            continue;
        }
        let (w, h, drift) = text_measure_cache.measure_fine(part, font_size, custom_font_id, bold, italic);
        let mut wbox = LayoutBox::new_text(String::from(part), font_size, bold, italic, color);
        wbox.custom_font_id = custom_font_id;
        wbox.link_url = link.clone();
        wbox.set_text_line(deco);
        out.push(InlineFragment {
            width: w,
            height: h,
            drift,
            layout_box: wbox,
            breaks_after: false,
        });
    }
}

fn usable_text_font_id(
    text: &str,
    font_size: FontSize,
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
/// Collect pipe-separated suggestions from a `<datalist>` referenced by the `list` attribute.
/// Returns None if no datalist is found, or Some(pipe_separated_options).
pub(super) fn collect_datalist_suggestions(dom: &Dom, input_node_id: NodeId) -> Option<String> {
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

/// Emit word fragments for normal text (collapse whitespace, break on words).
fn emit_word_fragments(
    text: &str,
    wrap: bool,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: crate::style::TextLine,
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
            let (sw, _sh, drift) = text_measure_cache.measure_fine(" ", font_size, font_id, bold, italic);
            let mut space_box =
                LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
            space_box.custom_font_id = font_id;
            space_box.link_url = link.clone();
            space_box.set_text_line(deco);
            out.push(InlineFragment {
                width: sw + word_spacing,
                height: 0, // No height: whitespace-only nodes must not set line height
                drift,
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
        let (sw, sh, drift) = text_measure_cache.measure_fine(" ", font_size, font_id, bold, italic);
        let mut space_box = LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
        space_box.custom_font_id = font_id;
        space_box.link_url = link.clone();
        space_box.set_text_line(deco);
        out.push(InlineFragment {
            width: sw + word_spacing,
            height: sh,
            drift,
            layout_box: space_box,
            breaks_after: false,
        });
    }

    while let Some(whole) = words.next() {
        // The last letter of the part before, with its font.
        let mut before: Option<(char, u32)> = None;
        let mut emit = |word: &str| {
            let font_id = usable_text_font_id(
                word,
                font_size,
                custom_font_id,
                bold,
                italic,
                text_measure_cache,
            );
            let (ww, wh, drift) = text_measure_cache.measure_fine(word, font_size, font_id, bold, italic);
            // The parts of a word are as far apart as its letters. Otherwise
            // they are wider together than the word was measured.
            let mut letters = word.chars();
            let first = letters.next();
            if let (Some((last, _)), Some(first), Some(part)) =
                (before.filter(|&(_, font)| font == font_id), first, out.last_mut())
            {
                let mut pair = String::from(last);
                pair.push(first);
                let mut fine = |text: &str| {
                    let (width, _, drift) = text_measure_cache.measure_fine(text, font_size, font_id, bold, italic);
                    width * FINE + drift
                };
                part.drift += fine(&pair) - fine(&pair[..last.len_utf8()]) - fine(&pair[last.len_utf8()..]);
            }
            before = letters.next_back().or(first).map(|last| (last, font_id));
            let mut wbox = LayoutBox::new_text(String::from(word), font_size, bold, italic, color);
            wbox.custom_font_id = font_id;
            wbox.link_url = link.clone();
            wbox.set_text_line(deco);
            out.push(InlineFragment {
                width: ww,
                height: wh,
                drift,
                layout_box: wbox,
                breaks_after: false,
            });
        };
        if wrap {
            super::breaks::parts(whole).for_each(emit);
        } else {
            emit(whole);
        }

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
            let (sw, sh, drift) = text_measure_cache.measure_fine(" ", font_size, space_font_id, bold, italic);
            // Apply word-spacing: add extra pixels to space between words.
            let mut sbox = LayoutBox::new_text(String::from(" "), font_size, bold, italic, color);
            sbox.custom_font_id = space_font_id;
            sbox.link_url = link.clone();
            sbox.set_text_line(deco);
            out.push(InlineFragment {
                width: sw + word_spacing,
                height: sh,
                drift,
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
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    color: u32,
    link: Option<String>,
    deco: crate::style::TextLine,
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
                let (sw, sh, drift) =
                    text_measure_cache.measure_fine(seg, font_size, custom_font_id, bold, italic);
                let mut sbox =
                    LayoutBox::new_text(String::from(seg), font_size, bold, italic, color);
                sbox.custom_font_id = custom_font_id;
                sbox.link_url = link.clone();
                sbox.set_text_line(deco);
                out.push(InlineFragment {
                    width: sw,
                    height: sh,
                    drift,
                    layout_box: sbox,
                    breaks_after: false,
                });
            }
        }

        if i < len && bytes[i] == b'\n' {
            let brk = LayoutBox::new(None, BoxType::Inline);
            out.push(InlineFragment {
                width: 0,
                height: font_size.px(),
                drift: 0,
                layout_box: brk,
                breaks_after: true,
            });
            i += 1;
        }
    }
}
