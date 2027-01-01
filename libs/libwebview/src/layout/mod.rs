//! Layout engine for the Surf web browser.
//!
//! Takes a DOM tree (`Dom`) and per-node computed styles (`ComputedStyle`)
//! and produces a tree of `LayoutBox`es with absolute positions and sizes.
//!
//! Sub-modules:
//!   - `block`: Block-level layout (`build_block`)
//!   - `flex`: Flexbox layout (`layout_flex`)
//!   - `inline`: Inline/text layout, form element fragments
//!   - `form`: Form field position collection

pub(crate) mod counters;
pub mod block;
pub(crate) mod flat;
pub mod flex;
pub mod form;
pub mod grid;
pub(crate) mod replaced;
mod tracks;
mod joined;
mod long_words;
pub mod inline;
pub mod table;

use crate::css::deferred::percent_of;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{NodeType, Dom, NodeId, Tag};
use crate::style::{ContentSize, FontSize, TablePart,
    resolve_inset, resolve_margins, AlignItems, BoxSizing, ClearVal, ComputedStyle, Direction,
    Display, FlexDirection, FloatVal, FontStyleVal, FontWeight, InlineAxisAlignment, ListStyle,
    ListStylePosition, OverflowVal, Position, PseudoStyles, TextAlignVal, TextDeco, TextTransform,
};
use crate::renderer::Extent;
use crate::ImageCache;

mod text_size;
mod numerals;
mod natural;
mod floats;
mod intrinsic;
mod positioned;
mod flow;
mod breaks;
mod change;
mod children;
pub(crate) mod letter;
pub(crate) mod markers;
#[cfg(test)]
mod generated_tests;
#[cfg(all(test, feature = "host"))]
mod tests;
#[cfg(test)]
mod line_width_tests;
mod columns;
pub(crate) mod controls;
pub mod rare;
mod runs;
mod page_root;
pub(crate) use page_root::html_height;
pub(crate) use text_size::*;
pub(crate) use numerals::*;
pub(crate) use natural::*;
pub(crate) use floats::*;
pub(crate) use intrinsic::*;
pub(crate) use positioned::*;
pub(crate) use flow::*;
mod reuse;
mod view;
use rare::{set_rare, BackgroundParts, EffectParts, FormParts, MaskParts, Rare};

// Re-export sub-module public items.
use block::{build_block, build_block_with_forced_outer_width};
pub(crate) use change::change;
pub use children::Children;
pub(crate) use children::ListMark;
pub(crate) use reuse::{LayoutReuse, ReuseSlot};
pub use form::{collect_form_positions, FormFieldPos};
use inline::{layout_inline_content, layout_inline_content_with_pseudo};

// ---------------------------------------------------------------------------
// Public data structures
// ---------------------------------------------------------------------------

/// Boxes that an inline element makes on top of its content.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum InlineRole {
    #[default]
    None,
    /// Paints the background and border on one line.
    Part,
    /// Paints nothing: the containing block of positioned descendants.
    Anchor,
}

/// Place of a layer in its stacking context: its level, then the order in the
/// document. The box of the context comes first, its plain content is (0, 0).
pub(crate) type LayerPlace = (i32, u32);
pub(crate) const CONTEXT_BOX: LayerPlace = (i32::MIN, 0);
pub(crate) const PLAIN_CONTENT: LayerPlace = (0, 0);

#[derive(Clone, PartialEq)]
pub struct LayoutBox {
    pub node_id: Option<NodeId>,
    /// The text node a run of glyphs comes from. It is not a box of its
    /// own, so it stays apart from `node_id`.
    pub text_node: Option<NodeId>,
    sibling_order: u32,
    /// Sizes of the columns and rows of a grid.
    pub(crate) grid_tracks: Option<alloc::sync::Arc<[Vec<i32>; 2]>>,
    pub box_type: BoxType,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub margin: Edges,
    // Preserve the most negative contribution when the top margin
    // collapses through several ancestors. The net value alone loses it.
    collapsed_top_negative: i32,
    // Float margin edges escape ordinary blocks up to the nearest BFC.
    escaping_floats: Box<[PlacedFloat]>,
    pub padding: Edges,
    pub children: Children,
    /// Text content for text runs.
    pub text: Option<String>,
    pub(crate) text_rtl: bool,
    /// Offset back to the logical inline position for text selection.
    pub(crate) text_logical_dx: i32,
    /// The text of a text run starts with a space.
    pub spaced: bool,
    pub font_size: FontSize,
    pub bold: bool,
    pub italic: bool,
    pub color: u32,
    pub bg_color: u32,
    pub(crate) background_color_specified: bool,
    pub accent_color: u32,
    pub uses_dark_color_scheme: bool,
    pub appearance_none: bool,
    /// A control that keeps the border and background of the browser.
    pub native_look: bool,
    pub border_color: u32,
    pub border_radius: i32,
    pub text_decoration: TextDeco,
    pub text_align: TextAlignVal,
    pub link_url: Option<String>,
    pub list_marker: Option<markers::Mark>,
    pub list_marker_inside: bool,
    /// Image source URL for `<img>` elements.
    pub image_src: Option<String>,
    pub image_width: Option<i32>,
    pub image_height: Option<i32>,
    /// Form field kind (for `<input>`, `<button>`, `<textarea>`, `<select>`).
    pub form_field: Option<FormFieldKind>,
    /// More about a form field.
    pub form: Rare<FormParts>,
    pub background: Rare<BackgroundParts>,
    pub mask: Rare<MaskParts>,
    pub effects: Rare<EffectParts>,
    /// If true, children that extend outside this box should be clipped.
    pub overflow_hidden: bool,
    /// Content is cut off on the left and right only.
    pub clips_across: bool,
    /// If true, this box is invisible but still takes up space.
    /// The box itself is not painted. Descendants may still be visible.
    pub visibility_hidden: bool,
    /// Neither the box nor anything inside it is painted.
    pub subtree_hidden: bool,
    /// If true, this box is skipped as a mouse/pointer event target.
    pub pointer_events_none: bool,
    /// Opacity: 0..255 (255 = fully opaque).
    pub opacity: i32,
    /// If true, this box is `position:fixed` and its x/y are viewport-relative.
    /// The renderer will ignore accumulated parent offsets and use x/y directly.
    pub is_fixed: bool,
    /// If true, this box is `position:absolute` or `position:fixed` — out of
    /// normal flow.  Used by `intrinsic_width()` to skip these children.
    pub is_out_of_flow: bool,
    /// True for any non-static positioned box.  This is separate from
    /// `is_out_of_flow`: position:relative/sticky stay in flow but participate
    /// in the positioned auto-z paint phase.
    pub is_positioned: bool,
    /// See `ComputedStyle::holds_absolute`.
    pub(crate) holds_absolute: bool,
    /// What this box stands for if an inline element made it.
    pub inline_role: InlineRole,
    /// Hypothetical in-flow static-position rectangle for abs/fixed alignment.
    /// For the anchor of an inline element on several lines: the upper right
    /// corner of its last part.
    pub static_position_x: Option<i32>,
    pub static_position_y: Option<i32>,
    pub static_position_width: Option<i32>,
    pub static_position_height: Option<i32>,
    /// Per-side border widths (litehtml-style).
    pub border_top_width: i32,
    pub border_right_width: i32,
    pub border_bottom_width: i32,
    pub border_left_width: i32,
    /// Per-side border colors.
    pub border_top_color: u32,
    pub border_right_color: u32,
    pub border_bottom_color: u32,
    pub border_left_color: u32,
    /// Per-corner radii.
    pub border_top_left_radius: i32,
    pub border_top_right_radius: i32,
    pub border_bottom_right_radius: i32,
    pub border_bottom_left_radius: i32,
    /// Box shadows.
    pub box_shadows: Vec<crate::style::BoxShadowVal>,
    /// Text shadows.
    pub text_shadows: Vec<crate::style::TextShadowVal>,
    /// Text overflow mode.
    pub text_overflow_ellipsis: bool,
    /// Letter spacing (px).
    /// Extra advance after each character, in hundredths of a pixel.
    pub letter_spacing: i32,
    /// How far `vertical-align` raises an inline fragment.
    pub(crate) baseline_shift: i32,
    /// Distance from the top of a line to its baseline.
    pub(crate) baseline: i32,
    /// Z-index for stacking context.
    pub z_index: i32,
    /// Whether z-index is `auto` (no explicit integer set).
    pub z_index_auto: bool,
    /// Whether this box creates a new stacking context (CSS2 §9.9.1).
    /// True for: positioned elements with explicit z-index, opacity < 1,
    /// elements with transform, etc.
    pub creates_stacking_context: bool,
    /// Per-side border styles.
    pub border_top_style: crate::style::BorderStyleVal,
    pub border_right_style: crate::style::BorderStyleVal,
    pub border_bottom_style: crate::style::BorderStyleVal,
    pub border_left_style: crate::style::BorderStyleVal,
    /// Text decoration color (0 = use text color).
    pub text_decoration_color: u32,
    /// Text decoration style.
    pub text_decoration_style: crate::style::TextDecorationStyle,
    /// Text decoration thickness (0 = auto).
    pub text_decoration_thickness: i32,
    /// Text underline offset (0 = auto).
    pub text_underline_offset: i32,
    /// Custom font ID from web fonts (0 = use system font based on bold/italic).
    pub custom_font_id: u32,
    /// If true, this box is `position:sticky`, see `view`.
    pub is_sticky: bool,
    /// `top` and `bottom` of a sticky box, None for `auto`.
    pub stick_to: [Option<i32>; 2],
    /// How far scrolling has moved a fixed or sticky box.
    pub(crate) view_shift: view::ViewShift,
    /// The box of a table row or row group.
    pub(crate) is_table_row: bool,
    /// CSS transform translation in percent of the box size (pct * 100).
    /// How far a transform moved this box, None without any transform.
    pub shift: Option<[i32; 2]>,
    /// Maximum Y extent of this subtree (relative to parent origin, like `y`).
    /// Computed by `compute_subtree_bottom()` after layout.  Used by the
    /// tile rasterizer to cull entire subtrees that are outside the tile.
    pub subtree_top: i32,
    pub subtree_bottom: i32,
    /// The width of the widest box, itself included.
    pub(crate) subtree_width: i32,
    /// True when this subtree contains fixed or sticky positioning that can
    /// move descendants independently of the normal parent offset chain.
    /// Visible-band culling must stay conservative in that case.
    pub subtree_has_viewport_positioned: bool,
    /// Skip ordinary text and flow runs while collecting positioned layers.
    pub(crate) subtree_has_positioned: bool,
    /// Boxes below still have to be placed by `resolve_absolute_alignment`.
    /// Known only while the children are settled.
    subtree_needs_alignment: bool,
    /// Unrotated subtree bounds cannot exclude a rotated descendant from a tile.
    pub subtree_has_rotation: bool,
    /// Scroll offset for overflow:auto/scroll containers (set via JS scrollTop).
    pub scroll_top: i32,
    /// Scroll offset for overflow:auto/scroll containers (set via JS scrollLeft).
    pub scroll_left: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BoxType {
    Block,
    Inline,
    InlineBlock,
    Anonymous,
    LineBox,
}

/// Kind of HTML form field for interactive rendering.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormFieldKind {
    TextInput,
    Password,
    Submit,
    Checkbox,
    Radio,
    Hidden,
    ButtonEl,
    Textarea,
    Range,
    Progress,
    Select,
    /// `<input type="number">` — text field + spinner buttons.
    Number,
    /// `<input type="color">` — color picker swatch.
    Color,
    /// `<input type="file">` — file picker button + label.
    File,
    /// `<input type="date">`.
    Date,
    /// `<input type="time">`.
    Time,
    /// `<input type="datetime-local">`.
    DatetimeLocal,
    /// `<input type="month">`.
    Month,
    /// `<input type="week">`.
    Week,
    /// `<meter>` element.
    Meter,
    /// `<input type="reset">` or `<button type="reset">`.
    Reset,
}

pub(super) fn textarea_should_use_single_line_search(dom: &Dom, node_id: NodeId) -> bool {
    if dom.tag(node_id) != Some(Tag::Textarea) {
        return false;
    }

    if attr_eq_ignore_ascii_case(dom, node_id, "name", "q")
        || attr_eq_ignore_ascii_case(dom, node_id, "role", "searchbox")
        || attr_contains_ignore_ascii_case(dom, node_id, "aria-label", "search")
        || attr_contains_ignore_ascii_case(dom, node_id, "aria-label", "suche")
        || attr_contains_ignore_ascii_case(dom, node_id, "title", "search")
        || attr_contains_ignore_ascii_case(dom, node_id, "title", "suche")
    {
        return true;
    }

    let rows = dom
        .attr(node_id, "rows")
        .and_then(parse_attr_int)
        .unwrap_or(2);
    rows <= 1
        && (attr_contains_ignore_ascii_case(dom, node_id, "class", "search")
            || attr_contains_ignore_ascii_case(dom, node_id, "id", "search")
            || attr_contains_ignore_ascii_case(dom, node_id, "placeholder", "search")
            || attr_contains_ignore_ascii_case(dom, node_id, "placeholder", "suche"))
}

fn attr_eq_ignore_ascii_case(dom: &Dom, node_id: NodeId, name: &str, expected: &str) -> bool {
    dom.attr(node_id, name)
        .is_some_and(|value| value.eq_ignore_ascii_case(expected))
}

fn attr_contains_ignore_ascii_case(dom: &Dom, node_id: NodeId, name: &str, needle: &str) -> bool {
    let Some(value) = dom.attr(node_id, name) else {
        return false;
    };
    contains_ignore_ascii_case(value, needle)
}

fn contains_ignore_ascii_case(value: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let value = value.as_bytes();
    let needle = needle.as_bytes();
    if needle.len() > value.len() {
        return false;
    }
    value
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Edges {
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub left: i32,
}

// ---------------------------------------------------------------------------
// Layout box constructors (pub(super) for sub-modules)
// ---------------------------------------------------------------------------

impl LayoutBox {
    /// Take over the line of a style for its text.
    pub(crate) fn set_text_line(&mut self, line: crate::style::TextLine) {
        self.text_decoration = line.kind;
        self.text_decoration_color = line.color;
        self.text_decoration_style = line.style;
        self.text_decoration_thickness = line.thickness;
        self.text_underline_offset = line.offset;
    }

    /// Take over the images of a style. The canvas gets its background from
    /// the root element, but not the mask.
    fn set_image_layers(&mut self, background: &crate::style::ComputedStyle, mask: &crate::style::ComputedStyle) {
        set_rare!(self, background, image, background.backdrop.background_image.clone());
        set_rare!(self, mask, image, mask.mask.mask_image.clone());
        set_rare!(self, background, size, background.backdrop.background_size);
        set_rare!(self, background, repeat, background.backdrop.background_repeat);
        set_rare!(self, background, clip, background.backdrop.background_clip);
        set_rare!(self, background, color_clip, background.background_color_clip());
        set_rare!(self, background, position_x, background.backdrop.background_position_x);
        set_rare!(self, background, position_x_is_percent, background.backdrop.background_position_x_is_percent);
        set_rare!(self, background, position_y, background.backdrop.background_position_y);
        set_rare!(self, background, position_y_is_percent, background.backdrop.background_position_y_is_percent);
        set_rare!(self, mask, size, mask.mask.mask_size);
        set_rare!(self, mask, repeat, mask.mask.mask_repeat);
        set_rare!(self, mask, clip, mask.mask.mask_clip);
        set_rare!(self, mask, origin, mask.mask.mask_origin);
        set_rare!(self, mask, position_x, mask.mask.mask_position_x);
        set_rare!(self, mask, position_x_is_percent, mask.mask.mask_position_x_is_percent);
        set_rare!(self, mask, position_y, mask.mask.mask_position_y);
        set_rare!(self, mask, position_y_is_percent, mask.mask.mask_position_y_is_percent);
        set_rare!(self, background, origin, background.backdrop.background_origin);
        set_rare!(self, background, offset, background.backdrop.background_offset);
        set_rare!(self, mask, offset, mask.mask.mask_offset);
        set_rare!(self, mask, rest, mask.lower_masks());
        set_rare!(self, background, rest, background.lower_background_layers());
    }

    /// All images of the background, top to bottom.
    pub(crate) fn background_layers(&self) -> impl DoubleEndedIterator<Item = crate::style::ImageLayer> + '_ {
        let first = (self.background.image != crate::style::BackgroundImageVal::None).then(|| crate::style::ImageLayer {
            image: self.background.image.clone(),
            size: self.background.size,
            repeat: self.background.repeat,
            clip: self.background.clip,
            origin: self.background.origin,
            x: crate::style::LayerPosition {
                value: self.background.position_x,
                percent: self.background.position_x_is_percent,
                offset: self.background.offset[0],
            },
            y: crate::style::LayerPosition {
                value: self.background.position_y,
                percent: self.background.position_y_is_percent,
                offset: self.background.offset[1],
            },
        });
        first.into_iter().chain(self.background.rest.iter().cloned())
    }

    /// Nothing inside mixes with layers outside of this box.
    pub(crate) fn is_stacking_context(&self) -> bool {
        self.creates_stacking_context
            || self.is_fixed
            || self.is_sticky
            || self.opacity != 255
            || self.effects.transform_rotate != 0
            || !self.effects.filter.is_none()
            || !matches!(self.mask.image, crate::style::BackgroundImageVal::None)
            || !matches!(self.effects.clip_path, crate::style::ClipPathVal::None)
    }

    /// The box is painted as a layer of the enclosing stacking context, not
    /// with the content around it (CSS 2, appendix E).
    pub(crate) fn is_layer(&self) -> bool {
        self.is_positioned || self.is_out_of_flow || self.is_stacking_context()
    }

    /// Level of the layer. Layers without a number share the zero.
    pub(crate) fn layer_level(&self) -> i32 {
        // The extremes are the backgrounds and modal dialogs.
        if self.z_index_auto { 0 } else { self.z_index.max(i32::MIN + 1) }
    }

    /// Whether the box contains absolute, and also fixed, descendants.
    pub(crate) fn contains_positioned(&self) -> (bool, bool) {
        let effect = self.effects.transform_rotate != 0
            || (self.effects.transform_sx, self.effects.transform_sy) != (1000, 1000)
            || (self.effects.transform_tx_pct, self.effects.transform_ty_pct) != (0, 0)
            || !self.effects.filter.is_none();
        (effect || self.holds_absolute || self.is_positioned || self.is_out_of_flow || self.is_fixed || self.is_sticky, effect)
    }

    /// Children in document order. Layout appends out-of-flow boxes last.
    pub(crate) fn children_in_order(&self) -> impl Iterator<Item = &LayoutBox> {
        let children = &self.children;
        let reordered = (self.subtree_has_positioned
            && children.windows(2).any(|p| p[0].sibling_order > p[1].sibling_order))
            .then(|| {
                let mut list: Vec<_> = children.iter().collect();
                list.sort_by_key(|child| child.sibling_order);
                list
            });
        (0..children.len()).map(move |i| reordered.as_ref().map_or_else(|| &children[i], |list| list[i]))
    }

    /// The box alone, for painting its surface in another place.
    pub(crate) fn without_children(&self) -> LayoutBox {
        LayoutBox { children: Children::default(), ..self.clone() }
    }

    /// Keep the native editor for input, selection and the caret, but let
    /// the CSS box own its surface. A transparent background is intentional.
    /// The native text editor already reserves eight pixels on either side.
    /// Keep any additional CSS inset clear for page-supplied icons.
    pub(crate) fn text_editor_bounds(&self, x: i32) -> (i32, i32) {
        if self.form.datalist.is_some() {
            return (x, self.width);
        }
        let left = (self.padding.left + self.border_left_width - 8).max(0);
        let right = (self.padding.right + self.border_right_width - 8).max(0);
        if self.width - left - right < 17 {
            return (x, self.width);
        }
        (x + left, self.width - left - right)
    }

    pub(super) fn new(node_id: Option<NodeId>, box_type: BoxType) -> Self {
        LayoutBox {
            node_id,
            text_node: None,
            sibling_order: 0,
            grid_tracks: None,
            box_type,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            margin: Edges::default(),
            collapsed_top_negative: 0,
            escaping_floats: Box::default(),
            padding: Edges::default(),
            children: Children::default(),
            text: None,
            text_rtl: false,
            text_logical_dx: 0,
            spaced: false,
            font_size: FontSize::MEDIUM,
            bold: false,
            italic: false,
            color: 0xFF000000,
            bg_color: 0,
            background_color_specified: false,
            accent_color: 0,
            uses_dark_color_scheme: false,
            appearance_none: false,
            native_look: false,
            border_color: 0,
            border_radius: 0,
            text_decoration: TextDeco::None,
            text_align: TextAlignVal::Left,
            link_url: None,
            list_marker: None,
            list_marker_inside: false,
            image_src: None,
            image_width: None,
            image_height: None,
            form_field: None,
            form: Rare::default(),
            background: Rare::default(),
            mask: Rare::default(),
            effects: Rare::default(),
            overflow_hidden: false,
            clips_across: false,
            visibility_hidden: false,
            subtree_hidden: false,
            pointer_events_none: false,
            opacity: 255,
            is_fixed: false,
            is_out_of_flow: false,
            is_positioned: false,
            holds_absolute: false,
            inline_role: InlineRole::None,
            static_position_x: None,
            static_position_y: None,
            static_position_width: None,
            static_position_height: None,
            border_top_width: 0,
            border_right_width: 0,
            border_bottom_width: 0,
            border_left_width: 0,
            border_top_color: 0,
            border_right_color: 0,
            border_bottom_color: 0,
            border_left_color: 0,
            border_top_left_radius: 0,
            border_top_right_radius: 0,
            border_bottom_right_radius: 0,
            border_bottom_left_radius: 0,
            // Shadows
            box_shadows: Vec::new(),
            text_shadows: Vec::new(),
            // Text overflow
            text_overflow_ellipsis: false,
            // Letter spacing
            letter_spacing: 0,
            baseline_shift: 0,
            baseline: 0,
            z_index: 0,
            z_index_auto: true,
            creates_stacking_context: false,
            border_top_style: crate::style::BorderStyleVal::None,
            border_right_style: crate::style::BorderStyleVal::None,
            border_bottom_style: crate::style::BorderStyleVal::None,
            border_left_style: crate::style::BorderStyleVal::None,
            text_decoration_color: 0,
            text_decoration_style: crate::style::TextDecorationStyle::Solid,
            text_decoration_thickness: 0,
            text_underline_offset: 0,
            custom_font_id: 0,
            is_sticky: false,
            stick_to: [None; 2],
            view_shift: Default::default(),
            is_table_row: false,
            subtree_top: 0,
            subtree_bottom: 0,
            subtree_width: 0,
            subtree_has_viewport_positioned: false,
            subtree_has_positioned: false,
            subtree_needs_alignment: false,
            subtree_has_rotation: false,
            shift: None,
            scroll_top: 0,
            scroll_left: 0,
        }
    }

    pub(super) fn new_text(
        text: String,
        font_size: FontSize,
        bold: bool,
        italic: bool,
        color: u32,
    ) -> Self {
        let mut b = LayoutBox::new(None, BoxType::Inline);
        b.spaced = text.starts_with([' ', '\t', '\n']);
        b.text = Some(text);
        b.font_size = font_size;
        b.bold = bold;
        b.italic = italic;
        b.color = color;
        b
    }
}

// ---------------------------------------------------------------------------
// Shared helpers (pub(super) for sub-modules)
// ---------------------------------------------------------------------------

/// Replaced elements can finish layout before the ordinary block epilogue.
/// Keep their transform origin and rotation in the same coordinate system.
fn apply_transform_rotation(bx: &mut LayoutBox, style: &ComputedStyle) {
    set_rare!(bx, effects, transform_origin_x, style.effects.transform_origin_x);
    set_rare!(bx, effects, transform_origin_x_is_percent, style.effects.transform_origin_x_is_percent);
    set_rare!(bx, effects, transform_origin_y, style.effects.transform_origin_y);
    set_rare!(bx, effects, transform_origin_y_is_percent, style.effects.transform_origin_y_is_percent);
    set_rare!(bx, effects, transform_rotate, style.effects.transform_rotate);
    bx.holds_absolute = style.holds_absolute();
    bx.creates_stacking_context |= style.is_transformed_layer();
}

pub(super) fn apply_transform_translation(bx: &mut LayoutBox, style: &ComputedStyle) {
    if style.effects.transform_tx == 0
        && style.effects.transform_ty == 0
        && style.effects.transform_tx_pct == 0
        && style.effects.transform_ty_pct == 0
    {
        return;
    }
    let [x, y] = transform_shift(bx, style);
    bx.x += x;
    bx.y += y;
    bx.shift = Some([x, y]);
}

fn transform_shift(bx: &LayoutBox, style: &ComputedStyle) -> [i32; 2] {
    let effects = &style.effects;
    let shift = [
        effects.transform_tx + percent_of(bx.width, effects.transform_tx_pct),
        effects.transform_ty + percent_of(bx.height, effects.transform_ty_pct),
    ];
    if !style.scales_its_transform() {
        return shift;
    }
    let scaled = |length: i32, scale: i32| (length as i64 * scale as i64 / 1000) as i32;
    [scaled(shift[0], effects.transform_sx), scaled(shift[1], effects.transform_sy)]
}

impl LayoutBox {
    /// Take over another transform. None if the box had none before, since
    /// a transform also changes where positioned descendants belong.
    pub(crate) fn retransform(&mut self, style: &ComputedStyle) -> Option<bool> {
        if self.holds_absolute != style.holds_absolute() {
            return None;
        }
        let before = (self.shift, self.effects.transform_rotate, self.effects.transform_sx, self.effects.transform_sy);
        let [x, y] = transform_shift(self, style);
        let after = (Some([x, y]), style.effects.transform_rotate, style.effects.transform_sx, style.effects.transform_sy);
        let Some([old_x, old_y]) = self.shift else {
            return (after == (Some([0, 0]), 0, 1000, 1000)).then_some(false);
        };
        // A scale of zero hides the descendants as well.
        if [self.effects.transform_sx, self.effects.transform_sy, style.effects.transform_sx, style.effects.transform_sy].contains(&0) {
            return None;
        }
        self.x += x - old_x;
        self.y += y - old_y;
        self.shift = after.0;
        set_rare!(self, effects, transform_rotate, style.effects.transform_rotate);
        (self.effects.transform_sx, self.effects.transform_sy) = (style.effects.transform_sx, style.effects.transform_sy);
        (self.effects.transform_tx_pct, self.effects.transform_ty_pct) = (style.effects.transform_tx_pct, style.effects.transform_ty_pct);
        Some(before != after)
    }

    /// Take over other positions of the same background images.
    pub(crate) fn move_background(&mut self, style: &ComputedStyle) -> bool {
        let before: Vec<_> = self.background_layers().map(|layer| (layer.x, layer.y)).collect();
        set_rare!(self, background, position_x, style.backdrop.background_position_x);
        set_rare!(self, background, position_x_is_percent, style.backdrop.background_position_x_is_percent);
        set_rare!(self, background, position_y, style.backdrop.background_position_y);
        set_rare!(self, background, position_y_is_percent, style.backdrop.background_position_y_is_percent);
        set_rare!(self, background, offset, style.backdrop.background_offset);
        set_rare!(self, background, rest, style.lower_background_layers());
        !self.background_layers().map(|layer| (layer.x, layer.y)).eq(before)
    }

    /// No point of the subtree is further away from the corner of this box.
    pub(crate) fn reach(&self) -> i32 {
        let scale = self.effects.transform_sx.abs().max(self.effects.transform_sy.abs()).max(1000) as i64;
        let own = (self.width.max(0) as i64 + self.height.max(0) as i64) * scale / 1000;
        let turned = if self.effects.transform_rotate != 0 { 3 } else { 1 };
        let mut reach = own;
        for child in &self.children {
            reach = reach.max(child.x.unsigned_abs() as i64 + child.y.unsigned_abs() as i64 + child.reach() as i64);
        }
        (reach * turned).min(1 << 24) as i32
    }

    /// Whether the page shows native controls inside, which paint themselves.
    pub(crate) fn holds_controls(&self) -> bool {
        self.form_field.is_some() || self.children.iter().any(Self::holds_controls)
    }

    /// Bounds and marks that follow from the children.
    pub(crate) fn update_extent(&mut self) {
        self.subtree_top = self.children.iter().map(|child| child.y + child.subtree_top).min().unwrap_or(0).min(0);
        self.subtree_bottom = self.children.iter().map(|child| child.y + child.subtree_bottom)
            .max().unwrap_or(0).max(self.height);
        self.subtree_has_rotation = self.effects.is_transformed()
            || self.children.iter().any(|child| child.subtree_has_rotation);
    }
}

pub(super) fn edges_from(top: i32, right: i32, bottom: i32, left: i32) -> Edges {
    Edges {
        top,
        right,
        bottom,
        left,
    }
}

pub(super) fn link_href(dom: &Dom, node_id: NodeId) -> Option<String> {
    if dom.tag(node_id) == Some(Tag::A) {
        dom.attr(node_id, "href").map(|s| String::from(s))
    } else {
        None
    }
}

pub(super) fn inherited_link(dom: &Dom, node_id: NodeId) -> Option<String> {
    let mut cur = Some(node_id);
    while let Some(id) = cur {
        if let Some(href) = link_href(dom, id) {
            return Some(href);
        }
        cur = dom.get(id).parent;
    }
    None
}

pub(super) fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

pub(super) fn ascii_lower_str<'a>(s: &str, buf: &'a mut [u8; 16]) -> &'a str {
    let len = s.len().min(16);
    for i in 0..len {
        let b = s.as_bytes()[i];
        buf[i] = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
    }
    core::str::from_utf8(&buf[..len]).unwrap_or("")
}

pub(super) fn intrinsic_form_control_width(
    dom: &Dom,
    styles: &[ComputedStyle],
    node_id: NodeId,
    minimum: bool,
) -> Option<i32> {
    let style = styles.get(node_id)?;
    let pad_border = inline_edges(style);
    let width = controls::content_width(dom, style, node_id)?;
    // During intrinsic sizing the containing block's width is still unknown.
    // Resolve percentage control widths later, when laying out the control.
    let percentage = style.width_pct.is_some()
        || style.mixed.width_calc.is_some_and(|(_, pct)| pct != 0);
    // A percentage-sized control can shrink below its preferred widget size.
    // Its definite minimum and border still contribute to the column minimum.
    let intrinsic = if minimum && percentage { 0 } else { width };
    let inside = if style.box_sizing == BoxSizing::BorderBox { pad_border } else { 0 };
    let specified = |width: i32| (width - inside).max(0);
    let width = style.width.map_or(intrinsic, specified).max(specified(style.min_width));
    Some(width + pad_border)
}

// ---------------------------------------------------------------------------
// Main entry point
// ---------------------------------------------------------------------------

/// Build a layout tree from the DOM and computed styles.
pub fn layout(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &mut PseudoStyles,
    viewport_width: i32,
    viewport_height: i32,
    images: &ImageCache,
) -> LayoutBox {
    layout_with_budget(
        dom,
        styles,
        pseudo,
        viewport_width,
        viewport_height,
        images,
        None,
        None,
    )
}

/// Build a layout tree from the DOM and computed styles, optionally stopping
/// normal-flow traversal once the initial document Y exceeds `layout_budget_bottom`.
pub fn layout_with_budget(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &mut PseudoStyles,
    viewport_width: i32,
    viewport_height: i32,
    images: &ImageCache,
    layout_budget_bottom: Option<i32>,
    style_budget_nodes: Option<usize>,
) -> LayoutBox {
    crate::debug_surf!(
        "[layout] layout start: {} nodes, viewport_width={}",
        dom.nodes.len(),
        viewport_width
    );
    #[cfg(feature = "debug_surf")]
    crate::debug_surf!(
        "[layout]   RSP=0x{:X} heap=0x{:X}",
        crate::debug_rsp(),
        crate::debug_heap_pos()
    );

    pseudo.flat = flat::FlatTree::new(dom, styles, pseudo);
    counters::resolve(dom, styles, pseudo);
    pseudo.check_generated_boxes(dom);

    let body_id = dom.find_body().unwrap_or(0);
    let html_style = dom.find_html().and_then(|html_id| styles.get(html_id));
    let style = &styles[body_id];

    let mut root = LayoutBox::new(Some(body_id), BoxType::Block);
    root.is_positioned = style.position != Position::Static;
    root.pointer_events_none = matches!(style.pointer_events, crate::style::PointerEventsVal::None);
    let body_bg_color = if style.background_color_is_current {
        style.color
    } else {
        style.background_color
    };
    let html_bg_color = html_style
        .map(|style| {
            if style.background_color_is_current {
                style.color
            } else {
                style.background_color
            }
        })
        .unwrap_or(0);
    // The canvas/background of the initial containing block comes from the
    // root element when body itself does not paint an opaque background.
    root.bg_color = if body_bg_color != 0 {
        body_bg_color
    } else {
        html_bg_color
    };
    // The body replaces the normal block box at the root. Carry its image
    // and positioning onto that box just as we do for the canvas color.
    let canvas = if body_bg_color == 0 && matches!(style.backdrop.background_image, crate::style::BackgroundImageVal::None)
        && style.backdrop.background_rest.is_none() {
        html_style.unwrap_or(style)
    } else {
        style
    };
    root.set_image_layers(canvas, style);
    root.color = style.color;
    root.accent_color = style.accent_color;
    root.uses_dark_color_scheme = style.color_scheme == crate::style::ColorSchemeVal::Dark;
    root.appearance_none = style.appearance == crate::style::AppearanceVal::None;
    // The box of <html> is not part of the tree. It only moves and narrows
    // the containing block of the body.
    let (html_x, html_y, html_bottom, html_width) = html_style
        .filter(|_| dom.find_html() != Some(body_id))
        .map_or((0, 0, 0, viewport_width), |html| html_content_box(html, viewport_width));
    let padding = |px: i32, pct: Option<i32>| {
        pct.map(|v| percent_of(html_width, v))
            .unwrap_or(px)
    };
    block::copy_borders(&mut root, style);
    root.padding = edges_from(
        padding(style.padding_top, style.mixed.padding_top_pct),
        padding(style.padding_right, style.mixed.padding_right_pct),
        padding(style.padding_bottom, style.mixed.padding_bottom_pct),
        padding(style.padding_left, style.mixed.padding_left_pct),
    );
    let (margin_top, margin_right, margin_bottom, margin_left) =
        resolve_margins(style, html_width);
    root.margin = edges_from(margin_top, margin_right, margin_bottom, margin_left);

    // The tree starts at body. Its border box can be narrower than the
    // viewport even though the canvas background covers the entire page.
    let edges = root.padding.left + root.padding.right + root.border_left_width + root.border_right_width;
    let available = html_width - margin_left - margin_right;
    let measured = match style.width {
        Some(w) if style.box_sizing == BoxSizing::ContentBox => w + edges,
        Some(w) => w,
        None => available,
    };
    root.width = constrained_outer_size(style, true, html_width, edges, measured);
    let remaining = (available - root.width).max(0);
    if style.margin_left_auto && style.margin_right_auto {
        root.margin.left = remaining / 2;
        root.margin.right = remaining - root.margin.left;
    } else if style.margin_left_auto {
        root.margin.left = remaining;
    } else if style.margin_right_auto {
        root.margin.right = remaining;
    }
    root.x = html_x + root.margin.left;
    let content_width = (root.width - edges).max(0);

    let own_height = page_root::BodyHeight::new(
        html_style.filter(|_| dom.find_html() != Some(body_id)),
        style,
        (viewport_width, viewport_height),
        root.padding.top + root.padding.bottom + root.border_top_width + root.border_bottom_width,
        !dom.quirks(),
    );
    let body_definite_h = own_height.definite();

    let child_ids = pseudo.children(dom, body_id);
    crate::debug_surf!(
        "[layout] body has {} direct children, content_width={}",
        child_ids.len(),
        content_width
    );

    // Dispatch to the correct layout mode based on body's display property.
    let height = if matches!(style.display, Display::Flex | Display::InlineFlex) {
        flex::layout_flex(
            dom,
            styles,
            pseudo,
            child_ids,
            content_width,
            body_definite_h,
            &mut root,
            images,
            viewport_width,
            (body_definite_h > 0).then_some(body_definite_h),
        )
    } else if matches!(style.display, Display::Grid | Display::InlineGrid) {
        let space = grid::GridSpace {
            width: content_width,
            height: (body_definite_h > 0).then_some(body_definite_h),
            min_height: style.min_height,
            ..grid::GridSpace::default()
        };
        grid::layout_grid(dom, styles, pseudo, child_ids, space, &mut root, images, viewport_width)
    } else {
        // Pass body's definite content height (or 0 if auto) so children
        // with `height: %` and `position: absolute; top:0; bottom:0` resolve correctly.
        layout_children(
            dom,
            styles,
            pseudo,
            child_ids,
            content_width,
            &mut root,
            body_id,
            images,
            viewport_width,
            viewport_height,
            body_definite_h,
            margin_top,
            layout_budget_bottom,
        )
    };

    // A block flow cursor already includes the top padding. The first
    // in-flow child may have collapsed its margin into the body.
    root.y = html_y + root.margin.top;
    let top = if matches!(
        style.display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    ) {
        root.padding.top + root.border_top_width
    } else {
        0
    };
    root.height = own_height.outer(height + top + root.padding.bottom + root.border_bottom_width);
    // Flex and grid layout leave out what is positioned, such as notices.
    if matches!(style.display, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid) {
        block::append_out_of_flow_children(
            dom, styles, pseudo, body_id, content_width, &mut root, images, viewport_width,
        );
    }
    let beside = beside_body(dom, styles, pseudo, images, &root, body_id, (html_x, html_width), (viewport_width, viewport_height));
    root.margin.bottom += html_bottom;

    // The initial containing block is the viewport. A positioned root element
    // takes its place.
    let around = html_style
        .filter(|html| dom.find_html() != Some(body_id) && html.holds_absolute())
        .map_or([0, 0, viewport_width, viewport_height], |html| {
            let [x, y, width, below] = html_border_box(html, viewport_width);
            let end = root.y + root.height + root.margin.bottom - below;
            let height = page_root::html_height(html, (viewport_width, viewport_height), end - y);
            [
                x + html.border_left.width,
                y + html.border_top.width,
                width - html.border_left.width - html.border_right.width,
                height - html.border_top.width - html.border_bottom.width,
            ]
        });
    resolve_absolute_alignment(dom, &mut root, styles, pseudo, images, around, viewport_width, viewport_height);
    root.children.extend(beside);

    if !dom.modal_dialogs.is_empty() {
        promote_dialogs(&mut root, dom, styles, pseudo, viewport_width, viewport_height);
    }

    // The document owns fixed layers outside any nested stacking context.
    root.creates_stacking_context = true;
    // Post-pass: compute subtree_bottom for tile rasterizer culling.
    compute_subtree_bottom(&mut root, None);

    crate::debug_surf!("[layout] layout done: root height={}", root.height);
    #[cfg(feature = "debug_surf")]
    crate::debug_surf!(
        "[layout]   RSP=0x{:X} heap=0x{:X}",
        crate::debug_rsp(),
        crate::debug_heap_pos()
    );
    root
}

/// Scripts hang notices directly below the root element, next to the body.
/// Their boxes follow the body in a box of their own. As the tree starts at
/// the body, that box is one of its children.
fn beside_body(
    dom: &Dom,
    styles: &[ComputedStyle],
    pseudo: &PseudoStyles,
    images: &ImageCache,
    body: &LayoutBox,
    body_id: NodeId,
    (left, width): (i32, i32),
    (viewport_width, viewport_height): (i32, i32),
) -> Option<LayoutBox> {
    let html = dom.find_html().filter(|&html| html != body_id)?;
    let nodes: Vec<NodeId> = pseudo.children(dom, html).iter().copied()
        .filter(|&id| id != body_id && dom.tag(id).is_some() && styles[id].display != Display::None)
        .collect();
    if nodes.is_empty() {
        return None;
    }
    let mut group = LayoutBox::new(None, BoxType::Block);
    group.x = left;
    group.y = body.y + body.height + body.margin.bottom;
    group.width = width;
    let top = group.y;
    group.height = layout_children(
        dom, styles, pseudo, &nodes, width, &mut group, html, images, viewport_width, viewport_height, 0, top, None,
    );
    let around = [0, 0, viewport_width, viewport_height];
    resolve_absolute_alignment(dom, &mut group, styles, pseudo, images, around, viewport_width, viewport_height);
    group.x -= body.x;
    group.y -= body.y;
    Some(group)
}

/// Content box of the root element: left and top edge, the space below it and
/// the width.
fn html_content_box(style: &ComputedStyle, viewport_width: i32) -> (i32, i32, i32, i32) {
    let [x, y, width, bottom] = html_border_box(style, viewport_width);
    let padding = block::resolve_box_padding(style, viewport_width);
    (
        x + style.border_left.width + padding.left,
        y + style.border_top.width + padding.top,
        bottom + style.border_bottom.width + padding.bottom,
        width - padding.left - padding.right - style.border_left.width - style.border_right.width,
    )
}

/// Left and top edge and width of the root element, and its bottom margin.
pub(crate) fn html_border_box(style: &ComputedStyle, viewport_width: i32) -> [i32; 4] {
    let (top, right, bottom, left) = resolve_margins(style, viewport_width);
    let padding = block::resolve_box_padding(style, viewport_width);
    let edges = padding.left + padding.right + style.border_left.width + style.border_right.width;
    let available = viewport_width - left - right;
    let measured = match style.width {
        Some(w) if style.box_sizing == BoxSizing::ContentBox => w + edges,
        Some(w) => w,
        None => available,
    };
    let width = constrained_outer_size(style, true, viewport_width, edges, measured).max(edges);
    let free = (available - width).max(0);
    let shift = match (style.margin_left_auto, style.margin_right_auto) {
        (true, true) => free / 2,
        (true, false) => free,
        _ => 0,
    };
    [left + shift, top, width, bottom]
}

// ---------------------------------------------------------------------------
// Block flow orchestration
// ---------------------------------------------------------------------------

/// Determine whether a node should generate a block-level box.
fn is_block_level(dom: &Dom, node_id: NodeId, style: &ComputedStyle) -> bool {
    // CSS §9.7: If `float` has a value other than `none`, the computed `display`
    // is forced to block-level (`inline`/`inline-block` → `block`).
    if style.float != crate::style::FloatVal::None
        && !matches!(
            style.position,
            crate::style::Position::Absolute | crate::style::Position::Fixed
        )
    {
        return true;
    }
    if matches!(
        style.display,
        Display::Block | Display::FlowRoot | Display::Flex | Display::Grid | Display::ListItem
    ) {
        return true;
    }
    if table::is_internal(style) {
        return true;
    }
    if let Some(tag) = dom.tag(node_id) {
        if tag == Tag::Hr {
            return true;
        }
        if tag.is_block()
            && style.display != Display::Inline
            && style.display != Display::InlineFlex
            && style.display != Display::InlineBlock
            && style.display != Display::InlineGrid
        {
            return true;
        }
    }
    false
}

/// Check whether `node_id` has an `<svg>` ancestor.  SVG inner markup is
/// stored as raw text by the HTML parser — it must never be rendered as
/// visible characters.  Walking the full ancestor chain (not just the
/// immediate parent) handles nested SVG elements like `<g>`, `<defs>`, etc.
pub(crate) fn is_inside_svg(dom: &Dom, node_id: NodeId) -> bool {
    let mut cur = dom.nodes.get(node_id).and_then(|n| n.parent);
    while let Some(pid) = cur {
        if dom.tag(pid) == Some(Tag::Svg) {
            return true;
        }
        cur = dom.nodes.get(pid).and_then(|n| n.parent);
    }
    false
}

// ---------------------------------------------------------------------------
// Float context — tracks placed floats for correct flow-around behaviour.
// ---------------------------------------------------------------------------

/// The legend that stands on the border of a fieldset
/// (https://html.spec.whatwg.org/multipage/rendering.html#rendered-legend).
fn rendered_legend(dom: &Dom, styles: &[ComputedStyle], children: &[NodeId], node: NodeId) -> Option<NodeId> {
    if dom.tag(node) != Some(Tag::Fieldset) {
        return None;
    }
    children.iter().copied().find(|&id| dom.tag(id) == Some(Tag::Legend) && {
        let style = &styles[id];
        style.display != Display::None && style.float == FloatVal::None
            && !matches!(style.position, Position::Absolute | Position::Fixed)
    })
}
