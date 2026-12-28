//! Parts of a style that few elements have.
//!
//! Every node of a page has a style. What belongs to grids, masks, images or
//! movement is kept apart and exists only where it differs from the initial
//! values.
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::types::*;
use crate::rare::{usual, Usual};

/// Tracks of a grid and the place in one.
#[derive(Clone, PartialEq)]
pub struct GridParts {
    pub grid_template_columns: Option<Arc<TrackList>>,
    pub grid_template_rows: Option<Arc<TrackList>>,
    pub grid_template_areas: Vec<GridArea>,
    pub grid_auto_columns: Vec<TrackSize>,
    pub grid_auto_rows: Vec<TrackSize>,
    pub grid_auto_flow_column: bool,
    pub grid_auto_flow_dense: bool,
    pub grid_column_start: GridLine,
    pub grid_column_end: GridLine,
    pub grid_row_start: GridLine,
    pub grid_row_end: GridLine,
}

usual!(GridParts {
    grid_template_columns: Option::None,
    grid_template_rows: Option::None,
    grid_template_areas: Vec::new(),
    grid_auto_columns: Vec::new(),
    grid_auto_rows: Vec::new(),
    grid_auto_flow_column: false,
    grid_auto_flow_dense: false,
    grid_column_start: GridLine::Auto,
    grid_column_end: GridLine::Auto,
    grid_row_start: GridLine::Auto,
    grid_row_end: GridLine::Auto,
});

/// Columns of an element, and breaks between those of its container.
#[derive(Clone, PartialEq)]
pub struct ColumnParts {
    /// Zero stands for `auto`, also for the width.
    pub count: i32,
    pub width: i32,
    /// `column-gap: 0` differs from `normal` here.
    pub zero_gap: bool,
    /// Shares of the container in `column-gap` and `row-gap`.
    pub gap_pct: i32,
    pub row_gap_pct: i32,
    pub fill_auto: bool,
    pub span_all: bool,
    pub rule: BorderSide,
    pub break_before: bool,
    pub break_after: bool,
    pub page_before: bool,
    pub page_after: bool,
    pub avoid_before: bool,
    pub avoid_after: bool,
    pub keep_together: bool,
}

usual!(ColumnParts {
    count: 0,
    width: 0,
    zero_gap: false,
    gap_pct: 0,
    row_gap_pct: 0,
    fill_auto: false,
    span_all: false,
    rule: BorderSide::none(),
    break_before: false,
    break_after: false,
    page_before: false,
    page_after: false,
    avoid_before: false,
    avoid_after: false,
    keep_together: false,
});

/// The mask of an element.
#[derive(Clone, PartialEq)]
pub struct StyleMask {
    pub mask_image: BackgroundImageVal,
    pub mask_offset: [i32; 2],
    pub mask_size: BackgroundSizeVal,
    pub mask_repeat: BackgroundRepeatVal,
    pub mask_clip: BackgroundClipVal,
    pub mask_origin: BackgroundClipVal,
    pub mask_position_x: i32,
    pub mask_position_x_is_percent: bool,
    pub mask_position_y: i32,
    pub mask_position_y_is_percent: bool,
    pub mask_rest: Option<alloc::boxed::Box<LayerTails>>,
    /// The way each mask joins those below it, starting over when too short.
    pub mask_composite: Vec<MaskComposite>,
}

usual!(StyleMask {
    mask_image: BackgroundImageVal::None,
    mask_offset: [0; 2],
    mask_size: BackgroundSizeVal::Auto,
    mask_repeat: BackgroundRepeatVal::Repeat,
    mask_clip: BackgroundClipVal::BorderBox,
    mask_origin: BackgroundClipVal::BorderBox,
    mask_position_x: 0,
    mask_position_x_is_percent: true,
    mask_position_y: 0,
    mask_position_y_is_percent: true,
    mask_rest: None,
    mask_composite: Vec::new(),
});

/// The images of a background and where they go.
#[derive(Clone, PartialEq)]
pub struct StyleBackground {
    pub background_image: BackgroundImageVal,
    pub background_size: BackgroundSizeVal,
    pub background_repeat: BackgroundRepeatVal,
    pub background_origin: BackgroundClipVal,
    /// Pixels added to the position, horizontal and vertical.
    pub background_offset: [i32; 2],
    pub background_rest: Option<alloc::boxed::Box<LayerTails>>,
    pub background_clip: BackgroundClipVal,
    pub background_position_x: i32,
    pub background_position_x_is_percent: bool,
    pub background_position_y: i32,
    pub background_position_y_is_percent: bool,
}

usual!(StyleBackground {
    background_image: BackgroundImageVal::None,
    background_size: BackgroundSizeVal::Auto,
    background_repeat: BackgroundRepeatVal::Repeat,
    background_origin: BackgroundClipVal::PaddingBox,
    background_offset: [0; 2],
    background_rest: None,
    background_clip: BackgroundClipVal::BorderBox,
    background_position_x: 0,
    background_position_x_is_percent: true,
    background_position_y: 0,
    background_position_y_is_percent: true,
});

/// Outline, transform, filters, clipping and movement.
#[derive(Clone, PartialEq)]
pub struct StyleEffects {
    pub outline_width: i32,
    pub outline_style: BorderStyleVal,
    pub outline_color: u32,
    pub outline_offset: i32,
    pub box_shadows: Vec<BoxShadowVal>,
    pub object_fit: ObjectFit,
    pub object_position_x: i32,
    pub object_position_x_is_percent: bool,
    pub object_position_y: i32,
    pub object_position_y_is_percent: bool,
    pub transform_tx: i32,
    pub transform_ty: i32,
    pub transform_tx_pct: i32,
    pub transform_ty_pct: i32,
    pub transform_origin_x: i32,
    pub transform_origin_x_is_percent: bool,
    pub transform_origin_y: i32,
    pub transform_origin_y_is_percent: bool,
    pub transform_sx: i32,
    pub transform_sy: i32,
    pub transform_rotate: i32,
    /// Reasons to hold absolute descendants besides the position, one bit each.
    pub holds: u16,
    pub filter: FilterVal,
    pub backdrop_filter: FilterVal,
    pub clip_path: ClipPathVal,
    pub clip_rect: Option<[i32; 4]>,
    pub border_image: Option<alloc::sync::Arc<super::border_image::BorderImage>>,
    pub transitions: Vec<TransitionDef>,
    pub animations: Vec<AnimationDef>,
}

usual!(StyleEffects {
    outline_width: 0,
    outline_style: BorderStyleVal::None,
    outline_color: 0xFF000000,
    outline_offset: 0,
    box_shadows: Vec::new(),
    object_fit: ObjectFit::Fill,
    object_position_x: 5000,
    object_position_x_is_percent: true,
    object_position_y: 5000,
    object_position_y_is_percent: true,
    transform_tx: 0,
    transform_ty: 0,
    transform_tx_pct: 0,
    transform_ty_pct: 0,
    transform_origin_x: 5000,
    transform_origin_x_is_percent: true,
    transform_origin_y: 5000,
    transform_origin_y_is_percent: true,
    transform_sx: 1000,
    transform_sy: 1000,
    transform_rotate: 0,
    holds: 0,
    filter: FilterVal::none(),
    backdrop_filter: FilterVal::none(),
    clip_path: ClipPathVal::None,
    clip_rect: None,
    border_image: None,
    transitions: Vec::new(),
    animations: Vec::new(),
});

/// What generated content consists of, and the counters.
#[derive(Clone, PartialEq)]
pub struct StyleGenerated {
    pub content: Option<String>,
    /// The content before counters got their numbers.
    pub(crate) content_template: Option<String>,
    pub content_url: Option<String>,
    pub counter_reset: Option<String>,
    pub counter_increment: Option<String>,
}

usual!(StyleGenerated {
    content: None,
    content_template: None,
    content_url: None,
    counter_reset: None,
    counter_increment: None,
});

/// Lengths that depend on the containing block: percentages of the
/// padding, and pixels plus percent of a mixed `calc()`, each times 100.
#[derive(Clone, PartialEq)]
pub struct StyleMixed {
    pub margin_top_calc: Option<(i32, i32)>,
    pub margin_right_calc: Option<(i32, i32)>,
    pub margin_bottom_calc: Option<(i32, i32)>,
    pub margin_left_calc: Option<(i32, i32)>,
    pub padding_top_pct: Option<i32>,
    pub padding_right_pct: Option<i32>,
    pub padding_bottom_pct: Option<i32>,
    pub padding_left_pct: Option<i32>,
    pub max_width_calc: Option<(i32, i32)>,
    pub min_width_calc: Option<(i32, i32)>,
    pub max_height_calc: Option<(i32, i32)>,
    pub min_height_calc: Option<(i32, i32)>,
    pub top_calc: Option<(i32, i32)>,
    pub right_calc: Option<(i32, i32)>,
    pub bottom_calc: Option<(i32, i32)>,
    pub left_calc: Option<(i32, i32)>,
    pub width_calc: Option<(i32, i32)>,
    pub height_calc: Option<(i32, i32)>,
    /// Pixels and percent of a mixed `calc()`, each times 100.
    pub flex_basis_calc: Option<(i32, i32)>,
}

usual!(StyleMixed {
    margin_top_calc: None,
    margin_right_calc: None,
    margin_bottom_calc: None,
    margin_left_calc: None,
    padding_top_pct: None,
    padding_right_pct: None,
    padding_bottom_pct: None,
    padding_left_pct: None,
    max_width_calc: None,
    min_width_calc: None,
    max_height_calc: None,
    min_height_calc: None,
    top_calc: None,
    right_calc: None,
    bottom_calc: None,
    left_calc: None,
    width_calc: None,
    height_calc: None,
    flex_basis_calc: None,
});

impl ComputedStyle {
    /// The cascade writes many initial values. Drop the parts that have
    /// nothing else in the end.
    pub(super) fn settle(&mut self) {
        self.grid.settle();
        self.mask.settle();
        self.backdrop.settle();
        self.effects.settle();
        self.generated.settle();
        self.mixed.settle();
        self.columns.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::ComputedStyle;

    #[test]
    fn a_plain_style_stays_small() {
        let size = core::mem::size_of::<ComputedStyle>();
        assert!(size <= 700, "{size}");
    }
}

/// Whether any `content` so far was an image.
static CONTENT_IMAGES: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub(crate) fn content_images_in_use() -> bool {
    CONTENT_IMAGES.load(core::sync::atomic::Ordering::Relaxed)
}

/// Every image for `content_url` passes through here.
pub(crate) fn content_image(url: Option<alloc::string::String>) -> Option<alloc::string::String> {
    if url.is_some() {
        CONTENT_IMAGES.store(true, core::sync::atomic::Ordering::Relaxed);
    }
    url
}
