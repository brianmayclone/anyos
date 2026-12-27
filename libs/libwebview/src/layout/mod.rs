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

mod breaks;
mod change;
mod children;
pub(crate) mod letter;
pub(crate) mod markers;
#[cfg(test)]
mod generated_tests;
#[cfg(test)]
mod line_width_tests;
mod columns;
pub(crate) mod controls;
pub mod rare;
mod runs;
mod page_root;
pub(crate) use page_root::html_height;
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
    pub border_width: i32,
    pub children: Children,
    /// Text content for text runs.
    pub text: Option<String>,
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
            border_width: 0,
            children: Children::default(),
            text: None,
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

pub(crate) fn resolve_font_id(custom_font_id: u32, bold: bool, italic: bool) -> u32 {
    if crate::is_synthetic_condensed_font_id(custom_font_id) {
        if bold {
            1
        } else if italic {
            3
        } else {
            0
        }
    } else if custom_font_id != 0 {
        custom_font_id
    } else if bold {
        1
    } else if italic {
        3
    } else {
        0
    }
}

pub(super) fn measure_text(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
) -> (i32, i32) {
    let (width, height) = measure_text_fine(text, font_size, custom_font_id, bold, italic);
    (whole_pixels(width), height)
}

/// Widths of text add up in 1/256 of a pixel and are rounded once.
pub(super) const FINE: i32 = 256;

pub(super) fn whole_pixels(fine: i32) -> i32 {
    (fine + FINE / 2).div_euclid(FINE)
}

/// Like `measure_text`, with the width in 1/256 of a pixel.
pub(crate) fn measure_text_fine(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
) -> (i32, i32) {
    let font_id = resolve_font_id(custom_font_id, bold, italic);
    if crate::is_ahem_font_id(font_id) {
        let glyph_count = text.chars().count() as i32;
        let size = font_size.px();
        return (glyph_count * size * FINE, size);
    }
    if font_size.is_zero() {
        return (0, 0);
    }
    let (mut w, h) = libfont_client::measure_fine(font_id, font_size.face(), text);
    let scale = crate::synthetic_font_width_scale_percent(custom_font_id);
    if scale != 100 {
        // Fallback for CSS families such as "Arial Narrow",
        // "sans-serif-condensed" or "Gotham XNarrow" while WOFF2 coverage is
        // still incomplete.  Real condensed faces are typically 70-85% of the
        // regular advance width; 76% keeps dense news navigation bars from
        // overflowing without making ordinary text microscopic.
        w = w * scale / 100;
    }
    (w, h as i32)
}

/// Size of the text in whole pixels, for everything but its letters.
pub(super) fn font_size_px(style: &ComputedStyle) -> i32 {
    style.font_size.px()
}

pub(super) fn is_bold(style: &ComputedStyle) -> bool {
    style.font_weight.is_bold()
}

pub(super) fn is_italic(style: &ComputedStyle) -> bool {
    matches!(style.font_style, FontStyleVal::Italic)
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

/// The parser keeps the markup of inline graphics as text.
fn is_svg(dom: &Dom, id: NodeId) -> bool {
    dom.tag(id) == Some(Tag::Svg)
}

fn format_decimal(out: &mut String, mut n: u32) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 0;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        out.push(buf[i] as char);
    }
}

/// a–z, then aa–az, ba–bz, … (CSS `lower-alpha` / `lower-latin`)
fn format_alpha(out: &mut String, n: u32, upper: bool) {
    if n == 0 {
        out.push(if upper { 'A' } else { 'a' });
        return;
    }
    let base: u32 = 26;
    // Convert to bijective base-26 (1=a, 26=z, 27=aa, …)
    let mut chars: [u8; 8] = [0; 8];
    let mut len = 0;
    let mut v = n;
    while v > 0 {
        v -= 1;
        chars[len] = (v % base) as u8;
        v /= base;
        len += 1;
    }
    for i in (0..len).rev() {
        let c = chars[i] + if upper { b'A' } else { b'a' };
        out.push(c as char);
    }
}

/// Standard roman numerals (I–MMMCMXCIX = 1–3999); fallback to decimal beyond that.
fn format_roman(out: &mut String, n: u32, upper: bool) {
    if n == 0 || n > 3999 {
        format_decimal(out, n);
        return;
    }
    const VALS: &[u32] = &[1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1];
    const SYMS: &[&str] = &[
        "M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I",
    ];
    let mut v = n;
    for (&val, &sym) in VALS.iter().zip(SYMS.iter()) {
        while v >= val {
            if upper {
                out.push_str(sym);
            } else {
                for c in sym.chars() {
                    out.push(c.to_ascii_lowercase());
                }
            }
            v -= val;
        }
    }
}

/// Generate the synthetic image-cache key for an inline `<svg>` node.
///
/// Must match the key produced by `surf::resources::inline_svg_key`.
pub(crate) fn svg_inline_key(node_id: NodeId) -> String {
    let mut s = String::from("__svg_");
    let mut n = node_id;
    if n == 0 {
        s.push('0');
    } else {
        let mut buf = [0u8; 20];
        let mut pos = 20usize;
        while n > 0 {
            pos -= 1;
            buf[pos] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        for &b in &buf[pos..] {
            s.push(b as char);
        }
    }
    s.push_str("__");
    s
}

fn parse_svg_viewbox_size(value: &str) -> Option<(i32, i32)> {
    let mut parts = [0i32; 4];
    let mut count = 0usize;
    for part in value
        .split(|ch: char| ch == ',' || ch.is_ascii_whitespace())
        .filter(|part| !part.is_empty())
    {
        if count >= 4 {
            break;
        }
        let mut int_part = 0i32;
        let mut saw_digit = false;
        for b in part.as_bytes() {
            if b.is_ascii_digit() {
                saw_digit = true;
                int_part = int_part
                    .saturating_mul(10)
                    .saturating_add((b - b'0') as i32);
            } else if *b == b'.' {
                break;
            } else if saw_digit {
                break;
            }
        }
        if !saw_digit {
            return None;
        }
        parts[count] = int_part;
        count += 1;
    }
    if count == 4 && parts[2] > 0 && parts[3] > 0 {
        Some((parts[2], parts[3]))
    } else {
        None
    }
}

/// The sizes a drawing names itself arrive with its style, unless a rule sets
/// them back to `auto`. Then they are its natural size.
fn natural_drawing(dom: &Dom, node_id: NodeId, style: &ComputedStyle) -> replaced::Natural {
    let view_box = dom
        .attr(node_id, "viewBox")
        .or_else(|| dom.attr(node_id, "viewbox"))
        .and_then(parse_svg_viewbox_size)
        .filter(|&(w, h)| w > 0 && h > 0);
    let length = |name| {
        let length = crate::inline_svg::length_in_pixels(dom.attr(node_id, name)?, font_size_px(style) as f32)?;
        Some(((length + 0.5) as i32).clamp(1, 65535))
    };
    let own = (length("width"), length("height"));
    let scaled = |size: i32, by: i32, from: i32| (size as i64 * by as i64 / from.max(1) as i64) as i32;
    let ratio = own.0.zip(own.1).or(view_box);
    replaced::Natural {
        size: match (own, ratio) {
            ((Some(w), Some(h)), _) => (w, h),
            ((Some(w), None), ratio) => (w, ratio.map_or(150, |(rw, rh)| scaled(w, rh, rw))),
            ((None, Some(h)), ratio) => (ratio.map_or(300, |(rw, rh)| scaled(h, rw, rh)), h),
            (_, ratio) => (300, ratio.map_or(150, |(rw, rh)| scaled(300, rh, rw))),
        },
        ratio,
        fills: own == (None, None) && view_box.is_some(),
    }
}

/// Outer width a drawing without a size of its own starts with as a flex or
/// grid item. `cross` is the height it is stretched to.
pub(super) fn filling_width(
    dom: &Dom, node_id: NodeId, images: &ImageCache, style: &ComputedStyle, available: i32, cross: Option<i32>,
) -> Option<i32> {
    if !matches!(dom.tag(node_id), Some(Tag::Svg | Tag::Img))
        || style.width.is_some() || style.width_pct.is_some() || style.mixed.width_calc.is_some()
        || style.height.is_some() || style.mixed.height_calc.is_some()
    {
        return None;
    }
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    let (w, h) = natural.ratio.filter(|_| natural.fills)?;
    let width = match cross {
        Some(cross) => {
            let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width
                + style.margin_top + style.margin_bottom;
            ((cross - down).max(0) as i64 * w as i64 / h as i64) as i32 + inline_edges(style)
        }
        None => available - style.margin_left - style.margin_right,
    };
    Some(width.max(0))
}

/// Outer width without margins of a floating or positioned picture that has a
/// ratio but no size. It fills the space instead of shrinking to nothing.
fn filled_width(dom: &Dom, node_id: NodeId, images: &ImageCache, style: &ComputedStyle, available: i32) -> Option<i32> {
    filling_width(dom, node_id, images, style, available, None)?;
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    let across = inline_edges(style);
    let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let around = replaced::Surroundings { width: Some(available), height: 0, edges: (across, down) };
    Some(replaced::used_size(style, natural, around).0.saturating_add(across))
}

/// Size and ratio a replaced element brings along. The attributes of an
/// image are hints of the cascade and only give the ratio until it is loaded;
/// without data it takes no space (HTML, 15.4.3).
/// The image a video shows: its frame, and the poster until there is one.
fn video_picture(dom: &Dom, id: NodeId, images: &ImageCache) -> String {
    let frame = crate::video_snapshot_key(id, dom.attr(id, "controls").is_some());
    match dom.poster(id).filter(|_| images.peek(&frame).is_none()) {
        Some(poster) => String::from(poster),
        None => frame,
    }
}

pub(super) fn natural_size(
    dom: &Dom,
    node_id: NodeId,
    images: &ImageCache,
    replacement: Option<&str>,
    style: &ComputedStyle,
) -> replaced::Natural {
    if replacement.is_none() && dom.tag(node_id) == Some(Tag::Svg) {
        return natural_drawing(dom, node_id, style);
    }
    let attributes = || {
        let from = dom.image_dimensions(node_id);
        let size = |name| dom.attr(from, name).and_then(parse_attr_int);
        (size("width"), size("height"))
    };
    let tag = dom.tag(node_id);
    if replacement.is_none() && matches!(tag, Some(Tag::Canvas | Tag::Video | Tag::Iframe)) {
        let (width, height) = attributes();
        // The size of the poster counts until that of the video is known.
        let poster = dom.poster(node_id).and_then(|url| images.peek(url)).map(|image| (image.width as i32, image.height as i32));
        if let (Some(size), None, None) = (poster, width, height) {
            return replaced::Natural { size, ratio: Some(size), fills: false };
        }
        let ratio = (width.unwrap_or(300), height.unwrap_or(150));
        return replaced::Natural {
            size: if tag == Some(Tag::Canvas) { ratio } else { (300, 150) },
            ratio: Some(ratio).filter(|_| tag != Some(Tag::Iframe)),
            fills: false,
        };
    }
    // A file with a view box alone has a ratio but no size.
    let source = replacement.or_else(|| dom.image_source(node_id).map(|src| src.url));
    let vector = source.and_then(|src| images.peek(src)).filter(|image| image.extent != Extent::Fixed);
    if let Some(image) = vector {
        let (w, h) = (image.width as i32, image.height as i32);
        if image.extent == Extent::Free {
            return replaced::Natural { size: (w, h), ratio: None, fills: false };
        }
        let size = (300, (300 * h as i64 / w.max(1) as i64) as i32);
        return replaced::Natural { size, ratio: Some((w, h)), fills: true };
    }
    let natural = match replacement {
        Some(src) => images.peek(src).map(|image| (image.width as i32, image.height as i32)),
        None => dom.image_source(node_id).and_then(|src| {
            let image = images.peek(src.url)?;
            Some((src.css_px(image.width), src.css_px(image.height)))
        }),
    };
    let ratio = natural.or_else(|| {
        let (width, height) = attributes();
        width.zip(height)
    });
    replaced::Natural { size: natural.unwrap_or((0, 0)), ratio, fills: false }
}

/// Outer width of a replaced element while its parent measures itself.
pub(super) fn replaced_max_content(
    dom: &Dom, styles: &[ComputedStyle], node_id: NodeId, style: &ComputedStyle, images: &ImageCache,
) -> i32 {
    let across = inline_edges(style);
    let down = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let by_parent = style.height_pct.is_some() || style.mixed.height_calc.is_some()
        || style.max_height.is_some_and(|limit| limit < 0) || style.mixed.max_height_calc.is_some();
    let height = if by_parent { height_around(dom, styles, node_id).unwrap_or(0) } else { 0 };
    let around = replaced::Surroundings { width: None, height, edges: (across, down) };
    let natural = natural_size(dom, node_id, images, style.generated.content_url.as_deref(), style);
    replaced::used_size(style, natural, around).0.saturating_add(across)
}

/// Content height of the box around `node_id`, if the styles alone tell it.
/// A picture as high as its box has its width from there, also while the
/// boxes around it still measure themselves.
fn height_around(dom: &Dom, styles: &[ComputedStyle], node_id: NodeId) -> Option<i32> {
    let parent = dom.nodes[node_id].parent?;
    let style = styles.get(parent)?;
    let outside = dom.nodes[parent].parent.and_then(|outer| styles.get(outer));
    let item = outside.is_some_and(|outer| matches!(outer.display, Display::Flex | Display::InlineFlex));
    if style.display == Display::Contents || style.display == Display::Inline && !item {
        return height_around(dom, styles, parent);
    }
    let edges = style.padding_top + style.padding_bottom + style.border_top.width + style.border_bottom.width;
    let sized = |height: i32| if style.box_sizing == BoxSizing::BorderBox { height - edges } else { height };
    if let Some(height) = style.height {
        return Some(sized(height).max(0));
    }
    if let Some(share) = style.height_pct {
        return height_around(dom, styles, parent).map(|height| sized(percent_of(height, share)).max(0));
    }
    // An item stretched across its line is as high as the container.
    let outer = outside.filter(|_| item && style.mixed.height_calc.is_none())?;
    let stretched = matches!(style.align_self.unwrap_or(outer.align_items), AlignItems::Stretch)
        && matches!(outer.flex_direction, FlexDirection::Row | FlexDirection::RowReverse)
        && outer.flex_wrap == crate::style::FlexWrap::Nowrap && !style.margin_top_auto && !style.margin_bottom_auto;
    if !stretched {
        return None;
    }
    height_around(dom, styles, parent)
        .map(|height| (height - style.margin_top - style.margin_bottom - edges).max(0))
}

fn scaled_image_dimension(size: i32, numerator: i32, divisor: i32) -> i32 {
    ((size as i64 * numerator as i64 + divisor as i64 / 2) / divisor.max(1) as i64).clamp(1, 65535)
        as i32
}

/// Parse a positive integer from an HTML attribute value.
///
/// Uses saturating arithmetic to prevent overflow; caps the result at
/// 65535 to keep layout dimensions safely within i32 range even after
/// subsequent multiplications (e.g. `cols * 8`).
pub(super) fn parse_attr_int(s: &str) -> Option<i32> {
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut val: i32 = 0;
    for &b in bytes {
        if b.is_ascii_digit() {
            val = val.saturating_mul(10).saturating_add((b - b'0') as i32);
            if val > 65535 {
                val = 65535;
                break;
            }
        } else {
            break;
        }
    }
    if val > 0 {
        Some(val)
    } else {
        None
    }
}

pub(super) fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// What `letter-spacing` adds to the width of a text.
pub(crate) fn letter_spacing_extent(spacing: i32, text: &str) -> i32 {
    if spacing == 0 {
        return 0;
    }
    (spacing * text.chars().count() as i32 + 50).div_euclid(100)
}

/// Like `letter_spacing_extent`, in 1/256 of a pixel.
pub(super) fn letter_spacing_fine(spacing: i32, text: &str) -> i32 {
    if spacing == 0 {
        return 0;
    }
    (spacing as i64 * text.chars().count() as i64 * FINE as i64 / 100) as i32
}

/// Height and distance from the top to the baseline of a text run.
pub(crate) fn font_metrics(font_size: FontSize, custom_font_id: u32, bold: bool, italic: bool) -> (i32, i32) {
    let font_id = resolve_font_id(custom_font_id, bold, italic);
    if font_size.is_zero() {
        return (0, 0);
    }
    let size = font_size.px();
    if crate::is_ahem_font_id(font_id) {
        return (size, (size * 4 + 2) / 5);
    }
    let height = libfont_client::line_height(font_id, font_size.face()) as i32;
    let ascent = libfont_client::ascent(font_id, font_size.face()).map_or(height * 4 / 5, |ascent| ascent as i32);
    (height, ascent)
}

pub(super) fn measure_collapsed_text_width(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    letter_spacing: i32,
    word_spacing: i32,
) -> i32 {
    whole_pixels(collapsed_text_width_fine(text, font_size, custom_font_id, bold, italic, letter_spacing, word_spacing))
}

pub(super) fn collapsed_text_width_fine(
    text: &str,
    font_size: FontSize,
    custom_font_id: u32,
    bold: bool,
    italic: bool,
    letter_spacing: i32,
    word_spacing: i32,
) -> i32 {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return 0;
    }

    let mut i = 0;
    let len = bytes.len();
    let mut words = 0usize;
    let mut width = 0i32;

    while i < len {
        while i < len && is_ascii_ws(bytes[i]) {
            i += 1;
        }
        if i >= len {
            break;
        }

        let start = i;
        while i < len && !is_ascii_ws(bytes[i]) {
            i += 1;
        }

        if let Ok(word) = core::str::from_utf8(&bytes[start..i]) {
            let (ww, _) = measure_text_fine(word, font_size, custom_font_id, bold, italic);
            let letter_extra = letter_spacing_fine(letter_spacing, word);
            if words > 0 {
                let (sw, _) = measure_text_fine(" ", font_size, custom_font_id, bold, italic);
                width += sw + word_spacing * FINE + letter_spacing_fine(letter_spacing, " ");
            }
            width += ww + letter_extra;
            words += 1;
        }
    }

    width
}

pub(super) fn trim_leading_ascii_ws(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() && is_ascii_ws(bytes[start]) {
        start += 1;
    }
    &text[start..]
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
        dom.has_doctype,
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

/// Promote each visible modal and its own backdrop in opening order. Removing
/// the box from its old parent also escapes ancestor clips and stacking contexts.
fn promote_dialogs(root: &mut LayoutBox, dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, w: i32, h: i32) {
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
fn on_top(mut layer: LayoutBox) -> LayoutBox {
    layer.is_positioned = true;
    layer.is_out_of_flow = true;
    layer.creates_stacking_context = true;
    layer.z_index_auto = false;
    layer.z_index = i32::MAX;
    layer.sibling_order = u32::MAX;
    layer
}

fn self_alignment_offset(align: AlignItems, available: i32, size: i32) -> i32 {
    match align {
        AlignItems::Center => (available - size) / 2,
        AlignItems::FlexEnd => available - size,
        _ => 0,
    }
}

/// How a flex or grid container places a child that is out of flow and has no
/// insets, as if it were the only item: across and down.
/// https://www.w3.org/TR/css-flexbox-1/#abspos-items
fn static_alignment(parent: &ComputedStyle, child: &ComputedStyle) -> Option<(AlignItems, AlignItems)> {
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

fn resolve_inline_alignment(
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

fn resolve_absolute_alignment(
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
fn constrained_outer_size(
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
fn holds_generated_boxes(bx: &LayoutBox) -> bool {
    bx.inline_role != InlineRole::Part
}

/// Generate out-of-flow content once, after normal layout. This also handles
/// block containers with no inline run and the body, which has no build_block().
fn insert_positioned_pseudo<'a>(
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
fn resolve_absolute_alignment_rec(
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

// ---------------------------------------------------------------------------
// Block flow orchestration
// ---------------------------------------------------------------------------

/// Layout a list of child node IDs within the given available width.
/// Appends resulting `LayoutBox`es to `parent.children` and returns the total
/// height consumed.
///
/// `viewport_w` is the full viewport width; required for correct `position:fixed`
/// sizing and placement (independent of the current containing block width).
pub(super) fn layout_children(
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
fn legacy_alignment(dom: &Dom, node: NodeId, align: TextAlignVal) -> TextAlignVal {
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

fn establishes_block_formatting_context(style: &ComputedStyle) -> bool {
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
fn contains_its_flow(dom: &Dom, styles: &[ComputedStyle], node: NodeId) -> bool {
    let around = core::iter::successors(dom.get(node).parent, |&id| dom.get(id).parent)
        .filter_map(|id| styles.get(id)).find(|style| style.display != Display::Contents);
    establishes_block_formatting_context(&styles[node])
        || dom.tag(node) == Some(Tag::Fieldset)
        || around.is_some_and(|style| matches!(style.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid))
}

/// CSS 2.1 §8.3.1 combines the largest positive and most negative
/// contributions. Keep both when a margin continues through a parent.
fn adjoining_margins(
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
pub(super) fn margins_meet(made: &LayoutBox, style: &ComputedStyle) -> bool {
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
pub(super) fn layout_children_ex_with_budget(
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

        // Handle `clear` property — advance cursor past cleared floats.
        // A float with it only moves itself, not what comes after it.
        let floats = style.float != FloatVal::None && is_block_level(dom, cid, style);
        if style.clear != ClearVal::None && !floats {
            let clear_to = float_ctx.clear_y(style.clear);
            let margin = if is_block_level(dom, cid, style) { style.margin_top } else { 0 };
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
            let parent_style = &styles[_parent_node];
            let child_style = &styles[cid];
            // A plain block keeps its width next to floats, only its lines
            // get shorter. Others stand beside the floats or, if they are too
            // wide, below them (CSS 2, section 9.5).
            let beside = !float_ctx.floats.is_empty() && shares_floats(dom, cid, child_style);
            let mut edge = if can_collapse_top {
                cursor_y
            } else {
                cursor_y + adjoining_margins(prev_margin_bottom, prev_negative, child_style.margin_top, 0).0 - prev_margin_bottom
            };
            if !beside && !float_ctx.floats.is_empty() {
                let edges = if child_style.box_sizing == BoxSizing::BorderBox { 0 } else { inline_edges(child_style) };
                let least = child_style.width.unwrap_or(0).max(child_style.min_width).max(0);
                if least > 0 {
                    let wide = least + edges + child_style.margin_left + child_style.margin_right;
                    let y = float_ctx.find_y_for_float(FloatVal::None, wide, 1, edge);
                    if y > edge {
                        edge = y;
                        cursor_y = y - child_style.margin_top;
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
                let child_margin_top = child_style.margin_top;
                let (collapsed, _) = adjoining_margins(prev_margin_bottom, prev_negative, child_margin_top, 0);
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
                        ordinal,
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
            let blank = line_boxes.iter().all(inline::is_blank_line) && placed_floats.is_empty();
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

/// Apply text-transform to a string.
/// The text as it is painted, which is what has to be measured.
pub(super) fn shown_text<'a>(text: &'a str, style: &ComputedStyle) -> alloc::borrow::Cow<'a, str> {
    match style.text_transform {
        TextTransform::None => text.into(),
        transform => apply_text_transform(text, transform).into(),
    }
}

pub(crate) fn apply_text_transform(text: &str, transform: TextTransform) -> String {
    match transform {
        TextTransform::None => String::from(text),
        TextTransform::Uppercase => {
            let mut out = String::with_capacity(text.len());
            for ch in text.chars() {
                for c in ch.to_uppercase() {
                    out.push(c);
                }
            }
            out
        }
        TextTransform::Lowercase => {
            let mut out = String::with_capacity(text.len());
            for ch in text.chars() {
                for c in ch.to_lowercase() {
                    out.push(c);
                }
            }
            out
        }
        TextTransform::Capitalize => {
            let mut out = String::with_capacity(text.len());
            let mut prev_ws = true;
            for ch in text.chars() {
                if prev_ws && ch.is_alphabetic() {
                    for c in ch.to_uppercase() {
                        out.push(c);
                    }
                } else {
                    out.push(ch);
                }
                prev_ws = ch.is_whitespace();
            }
            out
        }
    }
}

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

/// Hands the floats around a block to the layout of its content. Everything
/// in a block formatting context shares its floats (CSS 2, section 9.4.1).
#[derive(Default)]
pub(crate) struct Around {
    sent: core::cell::RefCell<Vec<PlacedFloat>>,
    /// Blocks being laid out that have floats beside them.
    open: core::cell::RefCell<Vec<(NodeId, Vec<PlacedFloat>)>>,
}

// Copies of the styles belong to other passes.
impl Clone for Around {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for Around {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Around {
    fn send(&self, floats: Vec<PlacedFloat>) {
        self.sent.replace(floats);
    }

    fn arrive(&self) -> Box<[PlacedFloat]> {
        core::mem::take(&mut *self.sent.borrow_mut()).into_boxed_slice()
    }

    fn enter(&self, node: NodeId, floats: &[PlacedFloat]) {
        if !floats.is_empty() {
            self.open.borrow_mut().push((node, floats.to_vec()));
        }
    }

    fn leave(&self, floats: &[PlacedFloat]) {
        if !floats.is_empty() {
            self.open.borrow_mut().pop();
        }
    }

    fn of(&self, node: NodeId) -> Vec<PlacedFloat> {
        self.open.borrow().last().filter(|(open, _)| *open == node).map(|(_, floats)| floats.clone()).unwrap_or_default()
    }
}

/// The room that floats leave for the lines of a paragraph.
pub(crate) struct LineSpace<'a> {
    floats: &'a mut FloatContext,
    /// Where the first line starts.
    top: i32,
    /// The floats that stood between the lines.
    placed: Vec<LayoutBox>,
}

impl LineSpace<'_> {
    /// Distance from the content edge and width of a line at `y`.
    fn at(&self, y: i32, height: i32) -> (i32, i32) {
        let y = self.top + y;
        (self.floats.left_intrusion_at(y, height), self.floats.available_width_at(y, height))
    }

    fn is_free(&self) -> bool {
        self.floats.floats.is_empty()
    }

    /// Place a float that belongs to a line at `y` or below it.
    fn place(&mut self, float: LayoutBox, style: &ComputedStyle, y: i32, edge: i32) {
        let float = self.floats.place(float, style, self.top + y, edge);
        self.placed.push(float);
    }

    /// The first position from `y` on with room for `width`.
    fn below(&self, y: i32, height: i32, width: i32) -> i32 {
        self.floats.find_y_for_float(FloatVal::None, width, height, self.top + y) - self.top
    }
}

/// Lay out a float, an inline block or an aligned block. Without a width of
/// its own it is as wide as its content (CSS 2, section 10.3.5).
fn build_fitting(
    dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId, available: i32,
    images: &ImageCache, viewport_w: i32, parent_height: i32,
) -> LayoutBox {
    let width = fitting_width(dom, styles, pseudo, id, available, available, images, viewport_w);
    block::build_block_internal(
        dom, styles, pseudo, id, available, images, viewport_w, parent_height, 0, None, width, None, None, None,
    )
}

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

/// The width of the border box, unless the box finds it on its own.
/// Percentages refer to the containing block of the width `basis`.
fn fitting_width(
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

/// Whether the content of a block flows around the floats beside it.
fn shares_floats(dom: &Dom, node: NodeId, style: &ComputedStyle) -> bool {
    matches!(style.display, Display::Block | Display::ListItem)
        && !establishes_block_formatting_context(style)
        && style.table_part == crate::style::TablePart::None
        && style.generated.content_url.is_none()
        && !matches!(dom.tag(node), Some(
            Tag::Hr | Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Input | Tag::Textarea
                | Tag::Select | Tag::Button | Tag::Fieldset | Tag::Table
        ))
}

#[derive(Clone, PartialEq)]
struct PlacedFloat {
    side: FloatVal, // Left or Right
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

pub(crate) struct FloatContext {
    floats: Vec<PlacedFloat>,
    container_width: i32,
}

impl FloatContext {
    fn new(container_width: i32) -> Self {
        FloatContext {
            floats: Vec::new(),
            container_width,
        }
    }

    /// Total width consumed by left floats overlapping the given Y band.
    fn left_intrusion_at(&self, y: i32, h: i32) -> i32 {
        let mut max_right = 0i32;
        for f in &self.floats {
            if f.side == FloatVal::Left && f.y < y.saturating_add(h) && f.y.saturating_add(f.height) > y {
                let right = f.x.saturating_add(f.width);
                if right > max_right {
                    max_right = right;
                }
            }
        }
        max_right
    }

    /// Total width consumed by right floats overlapping the given Y band.
    fn right_intrusion_at(&self, y: i32, h: i32) -> i32 {
        let mut max_left = self.container_width;
        for f in &self.floats {
            if f.side == FloatVal::Right && f.y < y.saturating_add(h) && f.y.saturating_add(f.height) > y {
                if f.x < max_left {
                    max_left = f.x;
                }
            }
        }
        self.container_width.saturating_sub(max_left)
    }

    /// Available horizontal space at a given Y band.
    fn available_width_at(&self, y: i32, h: i32) -> i32 {
        let li = self.left_intrusion_at(y, h);
        let ri = self.right_intrusion_at(y, h);
        self.container_width.saturating_sub(li).saturating_sub(ri).max(0)
    }

    /// Y position past which all floats matching `clear` are cleared.
    fn clear_y(&self, clear: ClearVal) -> i32 {
        let mut max_bottom = 0i32;
        for f in &self.floats {
            let dominated = match clear {
                ClearVal::Left => f.side == FloatVal::Left,
                ClearVal::Right => f.side == FloatVal::Right,
                ClearVal::Both => true,
                ClearVal::None => false,
            };
            if dominated {
                let bot = f.y.saturating_add(f.height);
                if bot > max_bottom {
                    max_bottom = bot;
                }
            }
        }
        max_bottom
    }

    /// Put a float at the first place from `y` on. `edge` is the distance of
    /// the content from the box around it.
    fn place(&mut self, mut placed: LayoutBox, style: &ComputedStyle, y: i32, edge: i32) -> LayoutBox {
        let width = placed.width + placed.margin.left + placed.margin.right;
        let height = placed.height + placed.margin.top + placed.margin.bottom;
        let y = self.find_y_for_float(style.float, width, height, y.max(self.clear_y(style.clear)));
        let x = if style.float == FloatVal::Left {
            self.left_intrusion_at(y, height)
        } else {
            self.container_width - self.right_intrusion_at(y, height) - width
        };
        // Relative positioning only moves what is painted.
        placed.x += edge + x + placed.margin.left;
        placed.y += y + placed.margin.top;
        self.add(PlacedFloat { side: style.float, x, y, width, height });
        placed
    }

    /// Find the Y position where a float of `width` can be placed.
    /// Only a float's lower edge can make more space available.
    fn find_y_for_float(&self, side: FloatVal, width: i32, height: i32, start_y: i32) -> i32 {
        // Nor may it start above an earlier float (CSS 2, 9.5.1, rule 5).
        let mut y = self.floats.iter().filter(|_| side != FloatVal::None).map(|float| float.y).fold(start_y, i32::max);
        loop {
            if self.available_width_at(y, height) >= width {
                return y;
            }
            // An oversized float without obstacles overflows at this
            // position. Never walk one pixel at a time through tall floats.
            let Some(bottom) = self.floats.iter()
                .filter(|f| f.y < y.saturating_add(height))
                .map(|f| f.y.saturating_add(f.height))
                .filter(|&bottom| bottom > y)
                .min()
            else { return y };
            y = bottom;
        }
    }

    fn add(&mut self, pf: PlacedFloat) {
        self.floats.push(pf);
    }
}

/// Compute max-content width (natural width with no wrapping) for a DOM node.
/// Used by `width: max-content`. Delegates to the flex measure helper.
pub(super) fn intrinsic_width(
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
fn has_auto_width(style: &ComputedStyle) -> bool {
    style.width.is_none() && style.width_pct.is_none() && style.mixed.width_calc.is_none()
        && !style.width_fit_content && !style.width_min_content && !style.width_max_content
}

/// Compute min-content width (minimum width without breaking words) for a DOM node.
/// Used by `width: min-content`. Approximated as the longest single text word.
pub(super) fn intrinsic_min_width(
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
pub(super) fn content_size(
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
fn contains_inline_size(style: &ComputedStyle) -> bool {
    style.container_type != crate::style::ContainerTypeVal::Normal && style.display != Display::Inline
}

fn measure_min_content(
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
pub(super) fn content_min_width(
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
fn takes_width(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
    let style = &styles[node_id];
    is_block_container(dom, styles, pseudo, node_id)
        || style.generated.content_url.is_some()
        || matches!(dom.tag(node_id), Some(
            Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Input
                | Tag::Textarea | Tag::Select | Tag::Button
        ))
}

/// Whether an element stands for itself instead of being a part of a line.
fn is_block_container(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node_id: NodeId) -> bool {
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

fn min_content_width(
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

fn shrink_abs_box_to_contents(abs_box: &mut LayoutBox) {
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

fn measure_abs_auto_width(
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

#[cfg(all(test, feature = "host"))]
#[test]
fn floats_among_inline_content() {
    // Place of each box in the paragraph as Chrome shows it.
    for (html, expected) in [
        ("<a><i></i><b></b><i></i></a>", &[(0, 0), (240, 0), (40, 0)][..]),
        ("<i></i><b class=l></b><i></i>", &[(60, 0), (0, 0), (100, 0)]),
        ("<i></i><b class='l t'></b><i></i><i></i><i></i><i></i><i></i><i></i><i></i>",
            &[(60, 0), (0, 0), (100, 0), (140, 0), (180, 0), (220, 0), (260, 0), (60, 20), (100, 20)]),
        ("<i></i><i></i><b style='width:250px'></b><i></i>", &[(0, 0), (40, 0), (50, 20), (80, 0)]),
        ("<i></i><br><i></i><b></b><i></i>", &[(0, 0), (0, 20), (240, 20), (40, 20)]),
        ("<i></i><b></b><b style='clear:both'></b>", &[(0, 0), (240, 0), (240, 30)]),
        ("<div style='text-align:center'><i></i><b class=l></b><i></i></div>", &[(140, 0), (0, 0), (180, 0)]),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>body {{ margin:0 }} section {{ width:300px; font:16px/20px monospace }}
            i {{ display:inline-block; vertical-align:top; width:40px; height:20px }} b {{ float:right; width:60px; height:30px }}
            .l {{ float:left }} .t {{ height:50px }}</style><section>{html}</section>"));
        let dom = view.dom().unwrap();
        let places: Vec<(i32, i32)> = (0..dom.nodes.len())
            .filter(|&id| matches!(dom.tag(id), Some(crate::dom::Tag::I | crate::dom::Tag::B)))
            .filter_map(|id| view.node_bounds(id)).map(|(x, y, _, _)| (x, y)).collect();
        assert_eq!(places, expected, "{html}");
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn positioned_drawings_take_the_width_there_is() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<style>div{position:relative;width:200px;height:30px}svg{position:absolute}</style>\
        <div><svg viewBox='0 0 40 20'></svg></div><div><svg viewBox='0 0 40 20' style='inset:0'></svg></div>\
        <div><svg style='inset:0'></svg></div><div><svg viewBox='0 0 40 20' style='left:20px;margin-right:10px'></svg></div>\
        <div><svg viewBox='0 0 40 20' style='height:100%'></svg></div>");
    let dom = page.dom().unwrap();
    let sizes: Vec<_> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::Svg))
        .filter_map(|id| page.node_bounds(id)).map(|(_, _, w, h)| (w, h)).collect();
    assert_eq!(sizes, [(200, 100), (200, 100), (300, 150), (170, 85), (60, 30)]);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn positioned_children_of_flex_and_grid_containers() {
    // Boxes as Chrome computes them.
    for (container, child, expected) in [
        ("display:flex", "", (54, 11, 32, 20)),
        ("display:flex", "right:16px", (544, 11, 32, 20)),
        ("display:flex", "left:5px;top:7px", (9, 8, 32, 20)),
        ("display:flex;justify-content:center;align-items:center", "", (265, 32, 32, 20)),
        ("display:flex;justify-content:center;align-items:center", "bottom:4px", (265, 56, 32, 20)),
        ("display:flex;justify-content:space-between", "align-self:center", (54, 32, 32, 20)),
        ("display:flex;flex-direction:row-reverse", "", (476, 11, 32, 20)),
        ("display:flex;flex-direction:column;align-items:center", "", (265, 11, 32, 20)),
        ("display:grid;justify-items:center;align-items:end", "", (282, 60, 32, 20)),
        ("display:grid;justify-items:center;align-items:end", "display:flex;right:16px", (544, 60, 32, 20)),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!(r#"<style>body {{ margin:0 }}
            #b {{ position:relative; width:594px; height:80px; padding:10px 84px 6px 50px; box-sizing:border-box }}
            #d {{ position:absolute; margin:1px 2px 0 4px }} i {{ display:block; width:32px; height:20px }}</style>
            <div id=b style="{container}"><b>x</b><div id=d style="{child}"><i></i></div></div>"#));
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("d")).unwrap();
        assert_eq!(view.node_bounds(node), Some(expected), "{container} / {child}");
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn absolute_flex_uses_positioned_ancestor_through_narrow_wrapper() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        header { position:relative; width:540px; height:80px; margin-left:20px }
        section { width:1px }
        nav { display:flex; position:absolute; right:8px; top:6px; gap:12px }
        a { width:80px; height:40px }
        </style>
        <header><section><nav id="nav"><a id="login">Sign in</a><a id="menu">Menu</a></nav></section></header>"#);
    let dom = view.dom().unwrap();
    for (id, x, width) in [("nav", 380, 172), ("login", 380, 80), ("menu", 472, 80)] {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        assert_eq!(view.node_bounds(node), Some((x, 6, width, 40)), "{id}");
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn fit_content_preserves_inline_auto_margins_and_capped_child() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        section { position:fixed; left:0; right:0; margin:auto;
                  width:fit-content; min-width:506px; max-width:800px }
        section { box-sizing:border-box; height:100%; max-height:52px }
        section * { box-sizing:inherit }
        form { display:inline-flex; margin:auto; width:100%; max-width:400px;
               height:100%; min-height:40px; padding-right:10px }
        span { width:900px }
        </style>
        <section id="panel"><form id="query"><span></span></form></section>"#);
    let dom = view.dom().unwrap();
    for (id, width) in [("panel", 506), ("query", 400)] {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        let (x, _, w, h) = view.node_bounds(node).unwrap();
        assert_eq!((x, w, h), (197, width, 52), "{id}");
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn positioned_boxes_are_as_wide_as_their_content_asks() {
    let mut view = crate::WebView::new_headless(1100, 800);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        .o { position:fixed; left:50%; top:0; width:max-content; padding:56px; max-width:1036px; margin:auto }
        .o > div { display:flex; flex-direction:column; height:20px }
        .f { display:flex; flex-direction:column } .f i { width:20px; height:10px } #w { flex-flow:wrap }
        </style>
        <div class=o id=a><div style="width:min(902px, calc(100vw - 96px))"></div></div>
        <div class=o id=b><div style="width:calc(100vw - 96px)"></div></div>
        <div class=o id=c style="position:absolute;width:fit-content"><div style="width:300px"></div></div>
        <div style="width:100px"><div id=d style="width:max-content"><div style="width:300px;height:1px"></div></div></div>
        <div class=f id=w><i></i><i id=e></i></div>"#);
    let dom = view.dom().unwrap();
    let bounds = |id: &str| {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        view.node_bounds(node).unwrap()
    };
    assert_eq!(["a", "b", "c", "d"].map(|id| bounds(id).2), [1014, 1116, 412, 300]);
    assert_eq!(bounds("e").0, 20, "flex-flow without a direction means a row");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn widths_of_blocks_flex_items_and_fieldsets() {
    // Left edge and width of every <b>, <legend> and <p>, as Chrome shows them.
    for (html, expected) in [
        ("<b style='margin:0 -10px'></b>", &[(-10, 620)][..]),
        ("<b style='margin-right:-10px'></b>", &[(0, 610)]),
        ("<div style='display:flex'><b style='flex:1;display:flex'><p></p><p></p></b></div>", &[(0, 800), (0, 400), (400, 400)]),
        ("<div style='display:flex'><b style='flex:1;min-width:0;display:flex'><p></p><p></p></b></div>",
            &[(0, 600), (0, 400), (400, 400)]),
        ("<div style='display:flex'><b style='flex:0 0 auto;min-width:100%;display:flex'><p></p><p></p></b></div>",
            &[(0, 800), (0, 400), (400, 400)]),
        ("<div style='display:flex;justify-content:center'><p></p><p></p></div>", &[(-100, 400), (300, 400)]),
        ("<div style='display:flex;justify-content:flex-end'><p></p><p></p></div>", &[(-200, 400), (200, 400)]),
        ("<div style='display:flex;justify-content:space-around'><p></p><p></p></div>", &[(0, 400), (400, 400)]),
        ("<div style='display:flex;flex-direction:column;align-items:center'><p style='width:700px'></p></div>", &[(-50, 700)]),
        ("<b style='float:left;max-width:20%'><i></i><i></i><i></i><i></i><i></i></b>", &[(0, 120)]),
        ("<b style='display:inline-block;min-width:50%'>x</b>", &[(0, 300)]),
        ("<fieldset><legend><i></i></legend></fieldset>", &[(16, 34)]),
        ("<fieldset style='display:flex;border:0;margin:0;padding:0'><legend><i></i></legend><b><i></i></b></fieldset>",
            &[(0, 34), (0, 30)]),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>body {{ margin:0; width:600px; font:16px/20px monospace }} b {{ display:block }}
            p {{ width:400px; height:10px; margin:0; flex:0 0 auto }} i {{ display:inline-block; width:30px; height:10px }}</style>{html}"));
        let dom = view.dom().unwrap();
        let places: Vec<(i32, i32)> = (0..dom.nodes.len())
            .filter(|&id| matches!(dom.tag(id), Some(Tag::B | Tag::P | Tag::Legend)))
            .filter_map(|id| view.node_bounds(id)).map(|(x, _, w, _)| (x, w)).collect();
        assert_eq!(places, expected, "{html}");
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn escaped_class_names_select() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js("<style>body { margin:0; width:600px } .\\32 xl\\:a { width:1px } .p > .\\32 xl\\:b { width:2px }
        .x,.\\32 xl\\:c,.y { width:3px } .g { &.\\32 n { width:4px } } .a\\,b { width:5px } .\\[ { width:6px } .z { width:7px }</style>
        <b class='2xl:a'></b><div class=p><b class='2xl:b'></b></div><b class='2xl:c'></b><b class='g 2n'></b><b class='a,b'></b>
        <b class='['></b><b class=z></b><style>b { display:block }</style>");
    let dom = view.dom().unwrap();
    let widths: Vec<i32> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::B))
        .filter_map(|id| view.node_bounds(id)).map(|place| place.2).collect();
    assert_eq!(widths, [1, 2, 3, 4, 5, 6, 7]);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn sizes_compare_percentages_with_the_container() {
    // Left edge and size of the box in a section of 240 by 100 pixels.
    for (style, expected) in [
        ("width:min(100%,400px)", (0, 240, 20)),
        ("width:max(100%,400px)", (0, 400, 20)),
        ("width:clamp(100px,50%,110px)", (0, 110, 20)),
        ("max-width:min(50%,500px)", (0, 120, 20)),
        ("width:calc(min(100%,400px) - 40px)", (0, 200, 20)),
        ("width:calc(-1 * max(-50%,-500px))", (0, 120, 20)),
        ("width:min(min(100%,400px),max(10%,230px))", (0, 230, 20)),
        ("height:min(50%,400px)", (0, 240, 50)),
        ("padding-top:calc(10% + 5px)", (0, 240, 49)),
        ("padding-block:max(5%,3px)", (0, 240, 44)),
        ("margin:0 min(10%,100px)", (24, 192, 20)),
        ("position:absolute;inset:min(10%,30px)", (24, 192, 80)),
        ("position:absolute;width:100%;left:0", (0, 240, 20)),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>* {{ box-sizing:border-box }} body {{ margin:0; font:16px/20px monospace }}
            section {{ position:relative; width:240px; height:100px }}</style><section><div style='{style}'>a</div></section>"));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::Div)).unwrap();
        let (x, _, w, h) = view.node_bounds(id).unwrap();
        assert_eq!((x, w, h), expected, "{style}");
    }
    // The content follows when the container turns out to be wider.
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js("<style>body { margin:0; position:relative; width:600px } section { width:95px }
        div { position:absolute; left:0; width:100% }</style><section><div><p>a</p></div></section>");
    let dom = view.dom().unwrap();
    let id = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::P)).unwrap();
    assert_eq!(view.node_bounds(id).unwrap().2, 600);
}
