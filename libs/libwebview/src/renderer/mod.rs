//! Display-list renderer with compositor-driven smooth scrolling.
//!
//! After layout, the tree is flattened into a sorted `Vec<DrawCmd>` (the
//! display list).  Each tile is rasterized by binary-searching for the
//! first command that overlaps the tile Y range, then linearly executing
//! commands until they fall below the tile.  This is O(k) per tile where
//! k = commands visible in the tile, compared to O(n) for a full tree walk.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libanyui_client::{self as ui, Widget};

use crate::layout::{FormFieldKind, LayoutBox, CONTEXT_BOX, PLAIN_CONTENT};
use crate::style::{
    BackgroundClipVal, BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal, TextDeco,
};

mod bidi;
mod cache;
mod display_list;
mod density;
mod drawing;
mod forms;
#[cfg(target_os = "none")]
mod gpu;
#[cfg(target_os = "none")]
pub use gpu::prepare_gpu_paint;
#[cfg(feature = "printing")]
pub(crate) mod print;
mod raster;
pub(crate) mod raster_utils;
mod signature;
mod tile;
mod types;
pub use drawing::{Drawing, SvgRenderer};

pub(crate) use cache::Extent;
pub(crate) use display_list::rotation_components;
pub use cache::{
    ImageCache, ImageEntry, PROGRESSIVE_BAND_VIEWPORTS_AFTER, PROGRESSIVE_BAND_VIEWPORTS_BEFORE,
};
pub use raster::parse_color_value;
pub(crate) use raster::gradient_axis;
pub use types::{FormControl, HitKind};

/// Public selection endpoints (document coordinates).
#[derive(Clone, Copy)]
pub struct TextSelectionPoints {
    pub ax: i32,
    pub ay: i32,
    pub fx: i32,
    pub fy: i32,
}

use raster::{parse_date_value, parse_time_value, rasterize_draw_cmd, rasterize_masked_cmd};
use raster_utils::{
    alpha_blend,
};
pub(crate) use raster_utils::interpolate_gradient_color;
use tile::{
    TileCache, TileCanvas, BUFFER_ZONE, IDLE_PRERENDER_CANVAS_VIEWPORTS_AFTER,
    IDLE_PRERENDER_CANVAS_VIEWPORTS_BEFORE, IDLE_PRERENDER_VIEWPORTS_AFTER,
    IDLE_PRERENDER_VIEWPORTS_BEFORE, INITIAL_VISIBLE_EXTRA_ROWS, MAX_TILES_PER_IDLE_PRERENDER_TICK,
    MAX_TILES_PER_IDLE_TICK, MAX_TILES_PER_SCROLL_TICK, MAX_TILE_CANVASES,
    MAX_TILE_CANVAS_CREATES_PER_IDLE_PRERENDER_TICK, MAX_TILE_CANVAS_CREATES_PER_IDLE_TICK,
    MAX_TILE_CANVAS_CREATES_PER_SCROLL_TICK, TILE_HEIGHT,
};
use display_list::TextSelection;
use types::{
    DisplayList, DrawCmd, DrawKind, DrawTransform, HitRegion, MaskLayer, RoundedClip,
};

/// Compute a clip path against the border box, shared by paint and DOM hit testing.
fn path_clip(bx: &LayoutBox, x: i32, y: i32, w: i32, h: i32) -> Option<RoundedClip> {
    let (edges, radius) = match &bx.effects.clip_path {
        crate::style::ClipPathVal::None => return None,
        crate::style::ClipPathVal::Inset { edges, radius } => (edges, radius),
        crate::style::ClipPathVal::Shape(shape) => {
            let outline = shape.outline(w, h);
            let (left, top, width, height) = outline.bounds();
            return Some(RoundedClip {
                exclude: false,
                inverse: None,
                rect: (x.saturating_add(left), y.saturating_add(top), width, height),
                radii: [0; 4],
                shape: Some(alloc::sync::Arc::new((outline, [x, y]))),
            });
        }
    };
    let [top, right, bottom, left] = *edges;
    let left = left.resolve(w);
    let top = top.resolve(h);
    let width = w.saturating_sub(left).saturating_sub(right.resolve(w)).max(0);
    let height = h.saturating_sub(top).saturating_sub(bottom.resolve(h)).max(0);
    let radius = radius.resolve(width.min(height)).max(0).min(width.min(height) / 2);
    Some(RoundedClip {
        exclude: false,
        inverse: None,
        rect: (x.saturating_add(left), y.saturating_add(top), width, height),
        radii: [radius; 4],
        shape: None,
    })
}

/// CSS 2.1 §11.1.2: rect() edges are coordinates from the top left
/// of the border box, unlike the distances in clip-path: inset().
fn positioned_clip(bx: &LayoutBox, x: i32, y: i32, w: i32, h: i32) -> Option<RoundedClip> {
    let [top, right, bottom, left] = bx.effects.clip_rect?;
    if !bx.is_out_of_flow && !bx.is_fixed {
        return None;
    }
    let right = if right == i32::MIN { w } else { right };
    let bottom = if bottom == i32::MIN { h } else { bottom };
    Some(RoundedClip {
        exclude: false,
        inverse: None,
        rect: (
            x.saturating_add(left),
            y.saturating_add(top),
            right.saturating_sub(left).max(0),
            bottom.saturating_sub(top).max(0),
        ),
        radii: [0; 4],
        shape: None,
    })
}

pub(crate) fn clip_path_contains(bx: &LayoutBox, x: i32, y: i32) -> bool {
    positioned_clip(bx, 0, 0, bx.width, bx.height)
        .is_none_or(|clip| raster::rounded_clip_contains(&clip, x, y))
        && path_clip(bx, 0, 0, bx.width, bx.height)
            .is_none_or(|clip| raster::rounded_clip_contains(&clip, x, y))
}

pub(crate) struct Renderer {
    tile_canvases: Vec<TileCanvas>,
    tile_cache: TileCache,
    density: density::TileDensity,
    doc_w: u32,
    doc_h: u32,
    pub hit_regions: Vec<HitRegion>,
    pub form_controls: Vec<FormControl>,
    pub link_map: Vec<(u32, String)>,
    pub(crate) tab_navigation: bool,
    link_cb: Option<ui::Callback>,
    link_cb_ud: u64,
    submit_cb: Option<ui::Callback>,
    submit_cb_ud: u64,
    last_scroll_y: i32,
    /// The display list — built once after layout, used for all tile rasterization.
    display_list: DisplayList,
    display_list_complete: bool,
    display_list_y_range: Option<(i32, i32)>,
    /// True when a scroll-time display-list expansion skipped the controls/
    /// hit-region walk; the next idle/repaint pass must rebuild them.
    controls_walk_pending: bool,
    /// Headless mode: rasterize into the tile cache only, never create or
    /// touch compositor controls (canvases, form controls). Required when a
    /// WebView runs off the UI thread (e.g. iframe snapshot rendering).
    headless: bool,
    /// The embedder has no widgets, so the page paints its controls.
    pub(crate) paints_controls: bool,
    /// Premultiplied canvas clear color for an embedded child document.
    pub(crate) frame_canvas: Option<u32>,
    /// Active mouse text selection in document coordinates.
    selection: Option<TextSelection>,
    selected: Option<SelectedText>,
}

include!("runtime/core.rs");
include!("runtime/following.rs");
include!("runtime/hit_test.rs");
include!("runtime/rendering.rs");
include!("runtime/tiles.rs");

#[cfg(all(test, feature = "host"))]
mod repeated_layout;

#[cfg(all(test, feature = "host"))]
mod rotation_tests;
