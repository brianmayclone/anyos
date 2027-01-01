use alloc::string::String;
use alloc::vec::Vec;

use super::display_list::TextSelection;
use crate::layout::FormFieldKind;
use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal, FontSize};

// ═══════════════════════════════════════════════════════════════════════════
// Hit regions
// ═══════════════════════════════════════════════════════════════════════════

pub(super) struct HitRegion {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) kind: HitKind,
}

pub enum HitKind {
    Submit(usize),
    /// Reset button — node_id of the reset element.
    Reset(usize),
    Range(usize),
    /// File input — node_id of the `<input type="file">` element.
    FileInput(usize),
    /// Color input — node_id of the `<input type="color">` element.
    ColorInput(usize),
}

// ═══════════════════════════════════════════════════════════════════════════
// Persistent form controls
// ═══════════════════════════════════════════════════════════════════════════

pub struct FormControl {
    pub control_id: u32,
    pub(crate) captures_tab: bool,
    pub node_id: usize,
    pub kind: FormFieldKind,
    /// The entries a list was filled with.
    pub(super) items: String,
    pub(super) seen: bool,
    pub(super) covered: bool,
    pub(super) transparent: bool,
    /// Document-space position and size (for host-mode hit-testing).
    pub doc_x: i32,
    pub doc_y: i32,
    pub doc_w: i32,
    pub doc_h: i32,
}

#[cfg(test)]
impl FormControl {
    pub(crate) fn test_text(control_id: u32, node_id: usize) -> Self {
        Self {
            control_id, node_id, captures_tab: false, kind: FormFieldKind::TextInput, items: String::new(),
            seen: true, covered: false, transparent: false, doc_x: 0, doc_y: 0, doc_w: 100, doc_h: 20,
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Display list — flat, Y-sorted draw commands
// ═══════════════════════════════════════════════════════════════════════════

/// A single draw command in absolute document coordinates.
#[derive(Clone)]
pub(super) struct DrawCmd {
    /// Document-space paint bounds used for culling and clip intersection.
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
    /// Untransformed source rect in document coordinates.
    pub(super) src_x: i32,
    pub(super) src_y: i32,
    pub(super) src_w: i32,
    pub(super) src_h: i32,
    /// The drawing operation.
    pub(super) kind: DrawKind,
    /// Optional clip rect (from parent with overflow:hidden).
    /// (clip_x, clip_y, clip_w, clip_h) — commands are clipped to this rect.
    pub(super) clip: Option<(i32, i32, i32, i32)>,
    /// Active CSS mask layers inherited from ancestors and this element.
    pub(super) masks: Vec<MaskLayer>,
    /// Active rounded overflow clips inherited from ancestors.
    pub(super) rounded_clips: Vec<RoundedClip>,
    /// Approximate composited opacity inherited from CSS opacity ancestors.
    pub(super) opacity: u8,
    /// Colour filters of the element and its ancestors, innermost first.
    pub(super) colors: Option<alloc::sync::Arc<[crate::style::ColorStep]>>,
    /// Composed rotation and scale inherited from ancestors and this element.
    pub(super) rotation: Option<DrawTransform>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DrawTransform {
    /// What one step along each axis of the source means on the page.
    pub(super) x: [f32; 2],
    pub(super) y: [f32; 2],
    pub(super) tx: f32,
    pub(super) ty: f32,
}

#[derive(Clone, Debug)]
pub(super) struct MaskLayer {
    pub(super) clip_rect: (i32, i32, i32, i32),
    pub(super) origin_rect: (i32, i32, i32, i32),
    pub(super) image: BackgroundImageVal,
    /// What `currentcolor` means in a gradient.
    pub(super) current: u32,
    pub(super) size: BackgroundSizeVal,
    pub(super) repeat: BackgroundRepeatVal,
    pub(super) position_x: i32,
    pub(super) position_x_is_percent: bool,
    pub(super) position_y: i32,
    pub(super) position_y_is_percent: bool,
    /// Pixels added to the position.
    pub(super) offset: [i32; 2],
    /// Transform of the element in thousandths. The rectangles include it.
    pub(super) scale: [i32; 2],
    /// How this mask joins the next one of the same element. The last mask of
    /// an element has none.
    pub(super) joins: Option<crate::style::MaskComposite>,
}

#[derive(Clone, Debug)]
pub(super) struct RoundedClip {
    /// Paint only outside the area, as shadows do.
    pub(super) exclude: bool,
    /// Document pixels map into the local coordinates of the clipping ancestor.
    pub(super) inverse: Option<DrawTransform>,
    pub(super) rect: (i32, i32, i32, i32),
    /// They fit the sides, see `spans::fit`.
    pub(super) radii: [i32; 4],
    /// An outline within the rectangle, and where its box begins.
    pub(super) shape: Option<alloc::sync::Arc<(crate::style::clip_shape::Outline, [i32; 2])>>,
}

/// Sides in the order top, right, bottom, left.
#[derive(Clone, Debug)]
pub(super) struct BorderSides {
    pub colors: [u32; 4],
    pub widths: [i32; 4],
    pub radii: [i32; 4],
    /// Lengths of a dash and of the gap after it, 0 for a solid side.
    pub dashes: [(i32, i32); 4],
}

#[derive(Clone)]
pub(super) enum DrawKind {
    /// A background image that repeats or has its own positioning area.
    Layer(alloc::boxed::Box<MaskLayer>),
    /// Read pixels already painted beneath this clipped tile region.
    BackdropBlur { radius: i32, radii: [i32; 4] },
    /// Fill a rectangle with a solid or alpha-blended color.
    Rect { color: u32 },
    /// Fill a rounded rectangle with corner radii.
    RoundedRect { color: u32, radii: [i32; 4] }, // [tl, tr, br, bl]
    Shadow(alloc::boxed::Box<super::raster::shadow::Shadow>),
    TextShadow(alloc::boxed::Box<super::raster::text_shadow::TextShadow>),
    /// Stroke a rounded rectangle border.
    RoundedBorder {
        color: u32,
        radii: [i32; 4],
        widths: [i32; 4], // [top, right, bottom, left]
    },
    /// A border whose sides differ in colour or are dashed. Sides meet on
    /// the line from the outer to the inner corner.
    BorderSides(alloc::boxed::Box<BorderSides>),
    BorderImage(alloc::boxed::Box<super::raster::border_image::Frame>),
    /// Fill a triangle with local coordinates relative to the draw command rect.
    Triangle {
        color: u32,
        p0: (i32, i32),
        p1: (i32, i32),
        p2: (i32, i32),
    },
    /// Draw a dashed/dotted horizontal or vertical border line.
    DashedLine {
        color: u32,
        dash_len: i32,
        gap_len: i32,
        vertical: bool,
    },
    Gradient(crate::style::PlacedGradient),
    /// Draw a text string.
    Text {
        color: u32,
        font_id: u32,
        font_size: FontSize,
        scale_x_percent: i32,
        /// Hundredths of a pixel after each character.
        letter_spacing: i32,
        synthesis: crate::FontSynthesis,
        text: String,
        // Line direction applies to selection even if no glyphs are reordered.
        rtl: bool,
        logical_dx: i32,
        visual: Option<alloc::boxed::Box<super::bidi::Visual>>,
    },
    /// Blit an image (looked up from ImageCache by src URL at rasterize time).
    Image {
        src: String,
        radii: [i32; 4],
        intrinsic_scale: [i32; 2],
        object_fit: crate::style::ObjectFit,
        object_position_x: i32,
        object_position_x_is_percent: bool,
        object_position_y: i32,
        object_position_y_is_percent: bool,
    },
}

/// A flat display list built from the layout tree in correct paint order.
///
/// Commands are emitted by walking the tree in CSS2 Appendix E stacking
/// order (negative z-index stacking contexts first, then in-flow content,
/// then positive z-index stacking contexts).  The resulting command list
/// is already in back-to-front paint order — no post-hoc sort needed.
pub(crate) struct DisplayList {
    /// Headless snapshots have no native controls to supply editable text.
    pub(super) headless: bool,
    pub(super) cmds: Vec<DrawCmd>,
    /// Layer of each command, only while flattening.
    pub(super) places: Vec<crate::layout::LayerPlace>,
    pub(super) place: crate::layout::LayerPlace,
    pub(super) layers: u32,
    /// Depth of `clip_stack` at the containing block of absolute and of fixed
    /// boxes. Deeper clips do not apply to them.
    pub(super) clip_bases: (usize, usize),
    /// Per-256px tile-row index into `cmds`.  Indices stay in paint order
    /// because they are appended while scanning `cmds` front-to-back.
    pub(super) tile_cmds: Vec<Vec<usize>>,
    /// Document-space intersection and the previous number of nonrectangular clips.
    pub(super) clip_stack: Vec<((i32, i32, i32, i32), usize)>,
    /// Current CSS mask layers during flatten.
    pub(super) mask_stack: Vec<MaskLayer>,
    /// Current rounded overflow clips during flatten.
    pub(super) rounded_clip_stack: Vec<RoundedClip>,
    /// Current effective opacity during flatten.
    pub(super) opacity_stack: Vec<u8>,
    /// Colour filters of the element and its ancestors, innermost first.
    pub(super) colors: Option<alloc::sync::Arc<[crate::style::ColorStep]>>,
    /// Active rotations and scales during flatten.
    pub(super) transform_stack: Vec<DrawTransform>,
    /// Maximum command height seen — used as search margin for binary search.
    pub(super) max_h: i32,
    /// Optional document-space Y cull range for fast initial paints.
    pub(super) cull_y_range: Option<(i32, i32)>,
    /// Active text selection (copied in from the renderer before painting).
    pub(super) selection: Option<TextSelection>,
}
