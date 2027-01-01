//! Cursor shapes — software and hardware cursor definitions and management.

use crate::compositor::Rect;

use super::Desktop;

// ── SW Cursor ──────────────────────────────────────────────────────────────

pub(crate) const CURSOR_W: u32 = 12;
pub(crate) const CURSOR_H: u32 = 18;

#[rustfmt::skip]
pub(crate) const CURSOR_BITMAP: [u8; (CURSOR_W * CURSOR_H) as usize] = [
    2,0,0,0,0,0,0,0,0,0,0,0,
    2,2,0,0,0,0,0,0,0,0,0,0,
    2,1,2,0,0,0,0,0,0,0,0,0,
    2,1,1,2,0,0,0,0,0,0,0,0,
    2,1,1,1,2,0,0,0,0,0,0,0,
    2,1,1,1,1,2,0,0,0,0,0,0,
    2,1,1,1,1,1,2,0,0,0,0,0,
    2,1,1,1,1,1,1,2,0,0,0,0,
    2,1,1,1,1,1,1,1,2,0,0,0,
    2,1,1,1,1,1,1,1,1,2,0,0,
    2,1,1,1,1,1,1,1,1,1,2,0,
    2,1,1,1,1,1,2,2,2,2,2,0,
    2,1,1,1,1,2,0,0,0,0,0,0,
    2,1,1,2,1,1,2,0,0,0,0,0,
    2,1,2,0,2,1,1,2,0,0,0,0,
    2,2,0,0,2,1,1,2,0,0,0,0,
    2,0,0,0,0,2,1,2,0,0,0,0,
    0,0,0,0,0,2,2,2,0,0,0,0,
];

// ── HW Cursor Shapes (ARGB8888) ───────────────────────────────────────────

const W: u32 = 0xFFFFFFFF; // white (fill)
const B: u32 = 0xFF000000; // black (outline)
const T: u32 = 0x00000000; // transparent

/// Cursor shape identifiers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Arrow,
    ResizeNS,
    ResizeEW,
    ResizeNWSE,
    ResizeNESW,
    Move,
    Hidden,
    /// A client paints its own pointer but still needs absolute mouse events.
    Transparent,
    /// Cursor for drags negotiated as `Copy` — arrow + small `+` badge.
    DragCopy,
    /// Cursor for drags negotiated as `Link` — arrow + small chain badge.
    DragLink,
    /// Cursor over a non-accepting target during a drag — arrow + slash circle.
    DragNoDrop,
}

// ── Arrow Cursor ───────────────────────────────────────────────────────────

const HW_ARROW_W: u32 = 12;
const HW_ARROW_H: u32 = 18;
const HW_ARROW_HOT_X: u32 = 0;
const HW_ARROW_HOT_Y: u32 = 0;

/// Compile-time ARGB arrow cursor pixels (converted from CURSOR_BITMAP).
/// Using a static array instead of a heap-allocated Vec ensures the pointer
/// is always valid — same pattern as all other cursor shapes.
#[rustfmt::skip]
static HW_ARROW: [u32; (HW_ARROW_W * HW_ARROW_H) as usize] = {
    const fn convert() -> [u32; (12 * 18) as usize] {
        let bitmap = CURSOR_BITMAP;
        let mut pixels = [T; (12 * 18) as usize];
        let mut i = 0;
        while i < pixels.len() {
            pixels[i] = match bitmap[i] {
                1 => W,
                2 => B,
                _ => T,
            };
            i += 1;
        }
        pixels
    }
    convert()
};

// ── N-S Resize Cursor ──────────────────────────────────────────────────────

const HW_RESIZE_NS_W: u32 = 11;
const HW_RESIZE_NS_H: u32 = 16;
const HW_RESIZE_NS_HOT_X: u32 = 5;
const HW_RESIZE_NS_HOT_Y: u32 = 8;

#[rustfmt::skip]
static HW_RESIZE_NS: [u32; (11 * 16) as usize] = [
    T,T,T,T,B,B,B,T,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,B,W,W,W,W,W,B,T,T,
    T,B,W,W,W,W,W,W,W,B,T,
    B,B,B,B,W,W,W,B,B,B,B,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    B,B,B,B,W,W,W,B,B,B,B,
    T,B,W,W,W,W,W,W,W,B,T,
    T,T,B,W,W,W,W,W,B,T,T,
    T,T,T,B,W,W,W,B,T,T,T,
    T,T,T,T,B,B,B,T,T,T,T,
];

// ── E-W Resize Cursor ──────────────────────────────────────────────────────

const HW_RESIZE_EW_W: u32 = 16;
const HW_RESIZE_EW_H: u32 = 11;
const HW_RESIZE_EW_HOT_X: u32 = 8;
const HW_RESIZE_EW_HOT_Y: u32 = 5;

#[rustfmt::skip]
static HW_RESIZE_EW: [u32; (16 * 11) as usize] = [
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,B,T,T,T,T,T,T,T,T,B,T,T,T,
    T,T,B,W,B,T,T,T,T,T,T,B,W,B,T,T,
    T,B,W,W,B,T,T,T,T,T,T,B,W,W,B,T,
    B,W,W,W,B,B,B,B,B,B,B,B,W,W,W,B,
    B,W,W,W,W,W,W,W,W,W,W,W,W,W,W,B,
    B,W,W,W,B,B,B,B,B,B,B,B,W,W,W,B,
    T,B,W,W,B,T,T,T,T,T,T,B,W,W,B,T,
    T,T,B,W,B,T,T,T,T,T,T,B,W,B,T,T,
    T,T,T,B,T,T,T,T,T,T,T,T,B,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
];

// ── NW-SE Resize Cursor ────────────────────────────────────────────────────

const HW_RESIZE_NWSE_W: u32 = 14;
const HW_RESIZE_NWSE_H: u32 = 14;
const HW_RESIZE_NWSE_HOT_X: u32 = 7;
const HW_RESIZE_NWSE_HOT_Y: u32 = 7;

#[rustfmt::skip]
static HW_RESIZE_NWSE: [u32; (14 * 14) as usize] = [
    B,B,B,B,B,B,B,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,
    B,W,W,W,B,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,
    B,W,B,W,W,W,B,T,T,T,T,T,T,T,
    B,B,T,B,W,W,W,B,T,T,T,T,T,T,
    B,T,T,T,B,W,W,W,B,T,T,T,T,T,
    T,T,T,T,T,B,W,W,W,B,T,T,T,B,
    T,T,T,T,T,T,B,W,W,W,B,T,B,B,
    T,T,T,T,T,T,T,B,W,W,W,B,W,B,
    T,T,T,T,T,T,T,T,B,W,W,W,W,B,
    T,T,T,T,T,T,T,T,T,B,W,W,W,B,
    T,T,T,T,T,T,T,T,B,W,W,W,W,B,
    T,T,T,T,T,T,T,B,B,B,B,B,B,B,
];

// ── NE-SW Resize Cursor ────────────────────────────────────────────────────

const HW_RESIZE_NESW_W: u32 = 14;
const HW_RESIZE_NESW_H: u32 = 14;
const HW_RESIZE_NESW_HOT_X: u32 = 7;
const HW_RESIZE_NESW_HOT_Y: u32 = 7;

#[rustfmt::skip]
static HW_RESIZE_NESW: [u32; (14 * 14) as usize] = [
    T,T,T,T,T,T,T,B,B,B,B,B,B,B,
    T,T,T,T,T,T,T,T,B,W,W,W,W,B,
    T,T,T,T,T,T,T,T,T,B,W,W,W,B,
    T,T,T,T,T,T,T,T,B,W,W,W,W,B,
    T,T,T,T,T,T,T,B,W,W,W,B,W,B,
    T,T,T,T,T,T,B,W,W,W,B,T,B,B,
    T,T,T,T,T,B,W,W,W,B,T,T,T,B,
    B,T,T,T,B,W,W,W,B,T,T,T,T,T,
    B,B,T,B,W,W,W,B,T,T,T,T,T,T,
    B,W,B,W,W,W,B,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,
    B,W,W,W,B,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,
    B,B,B,B,B,B,B,T,T,T,T,T,T,T,
];

// ── Drag Copy Cursor (arrow + small "+" badge in lower-right) ─────────────

const HW_DRAG_COPY_W: u32 = 24;
const HW_DRAG_COPY_H: u32 = 24;
const HW_DRAG_COPY_HOT_X: u32 = 0;
const HW_DRAG_COPY_HOT_Y: u32 = 0;

#[rustfmt::skip]
static HW_DRAG_COPY: [u32; (24 * 24) as usize] = [
    B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,W,W,B,T,T,T,T,T,T,T,B,B,B,B,B,B,B,B,T,
    B,W,W,B,T,B,W,W,B,T,T,T,T,T,T,B,W,W,W,W,W,W,B,T,
    B,W,B,T,T,B,W,W,B,T,T,T,T,T,T,B,W,W,B,B,W,W,B,T,
    B,B,T,T,T,T,B,W,W,B,T,T,T,T,T,B,W,W,B,B,W,W,B,T,
    T,T,T,T,T,T,B,W,W,B,T,T,T,T,T,B,W,B,B,B,B,W,B,T,
    T,T,T,T,T,T,T,B,B,T,T,T,T,T,T,B,W,B,B,B,B,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,B,B,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,B,B,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,W,W,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,B,B,B,B,B,B,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
];

// ── Drag Link Cursor (arrow + small "→" badge in lower-right) ─────────────

const HW_DRAG_LINK_W: u32 = 24;
const HW_DRAG_LINK_H: u32 = 24;
const HW_DRAG_LINK_HOT_X: u32 = 0;
const HW_DRAG_LINK_HOT_Y: u32 = 0;

#[rustfmt::skip]
static HW_DRAG_LINK: [u32; (24 * 24) as usize] = [
    B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,W,W,B,T,T,T,T,T,T,T,B,B,B,B,B,B,B,B,T,
    B,W,W,B,T,B,W,W,B,T,T,T,T,T,T,B,W,W,W,W,W,W,B,T,
    B,W,B,T,T,B,W,W,B,T,T,T,T,T,T,B,W,W,W,B,W,W,B,T,
    B,B,T,T,T,T,B,W,W,B,T,T,T,T,T,B,W,B,W,W,B,W,B,T,
    T,T,T,T,T,T,B,W,W,B,T,T,T,T,T,B,W,B,B,W,B,W,B,T,
    T,T,T,T,T,T,T,B,B,T,T,T,T,T,T,B,W,B,W,W,B,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,W,B,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,W,W,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,W,W,W,W,W,W,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,B,B,B,B,B,B,B,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
];

// ── Drag No-Drop Cursor (arrow + circle-with-slash badge) ─────────────────

const HW_DRAG_NODROP_W: u32 = 24;
const HW_DRAG_NODROP_H: u32 = 24;
const HW_DRAG_NODROP_HOT_X: u32 = 0;
const HW_DRAG_NODROP_HOT_Y: u32 = 0;

#[rustfmt::skip]
static HW_DRAG_NODROP: [u32; (24 * 24) as usize] = [
    B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,W,W,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,W,W,W,B,B,B,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    B,W,W,W,B,W,W,B,T,T,T,T,T,T,T,T,B,B,B,B,B,T,T,T,
    B,W,W,B,T,B,W,W,B,T,T,T,T,T,T,B,B,W,W,W,B,B,T,T,
    B,W,B,T,T,B,W,W,B,T,T,T,T,T,T,B,W,W,W,B,W,B,T,T,
    B,B,T,T,T,T,B,W,W,B,T,T,T,T,B,W,W,W,B,W,W,B,T,T,
    T,T,T,T,T,T,B,W,W,B,T,T,T,T,B,W,W,B,W,W,W,B,T,T,
    T,T,T,T,T,T,T,B,B,T,T,T,T,T,B,W,B,W,W,W,W,B,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,B,W,W,W,W,B,B,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,B,B,B,B,B,B,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
    T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,T,
];

// ── Move/Grab Cursor ───────────────────────────────────────────────────────

const HW_MOVE_W: u32 = 15;
const HW_MOVE_H: u32 = 15;
const HW_MOVE_HOT_X: u32 = 7;
const HW_MOVE_HOT_Y: u32 = 7;

#[rustfmt::skip]
static HW_MOVE: [u32; (15 * 15) as usize] = [
    T,T,T,T,T,T,B,B,B,T,T,T,T,T,T,
    T,T,T,T,T,B,W,W,W,B,T,T,T,T,T,
    T,T,T,T,B,W,W,W,W,W,B,T,T,T,T,
    T,T,T,T,T,B,W,W,W,B,T,T,T,T,T,
    T,T,B,T,T,B,W,W,W,B,T,T,B,T,T,
    T,B,W,B,B,B,W,W,W,B,B,B,W,B,T,
    B,W,W,W,W,W,W,W,W,W,W,W,W,W,B,
    B,W,W,W,W,W,W,W,W,W,W,W,W,W,B,
    B,W,W,W,W,W,W,W,W,W,W,W,W,W,B,
    T,B,W,B,B,B,W,W,W,B,B,B,W,B,T,
    T,T,B,T,T,B,W,W,W,B,T,T,B,T,T,
    T,T,T,T,T,B,W,W,W,B,T,T,T,T,T,
    T,T,T,T,B,W,W,W,W,W,B,T,T,T,T,
    T,T,T,T,T,B,W,W,W,B,T,T,T,T,T,
    T,T,T,T,T,T,B,B,B,T,T,T,T,T,T,
];

// ── Desktop Cursor Methods ─────────────────────────────────────────────────

// GPU commands borrow the pixel pointer until submission, which may take
// place after another shape change. Keep all variants in immutable storage.
struct Sprite {
    width: u32,
    height: u32,
    hot_x: u32,
    hot_y: u32,
    pixels: [u32; 36 * 36],
}

impl Sprite {
    const fn new(src: &[u32], w: u32, h: u32, x: u32, y: u32, pct: u32) -> Self {
        let width = (w * pct + 50) / 100;
        let height = (h * pct + 50) / 100;
        assert!(width <= 36 && height <= 36 && w * h == src.len() as u32);
        let mut pixels = [0; 36 * 36];
        let mut i = 0;
        // Exact area coverage in integer source/destination grid units.
        // Weight straight RGB by alpha so transparent edges stay colorless.
        while i < width * height {
            let left = i % width * w;
            let top = i / width * h;
            let (mut a, mut r, mut g, mut b) = (0, 0, 0, 0);
            let mut py = top;
            while py < top + h {
                let ny = ((py / height) + 1) * height;
                let ny = if ny > top + h { top + h } else { ny };
                let mut px = left;
                while px < left + w {
                    let nx = ((px / width) + 1) * width;
                    let nx = if nx > left + w { left + w } else { nx };
                    let color = src[(py / height * w + px / width) as usize];
                    let weight = (color >> 24) * (ny - py) * (nx - px);
                    a += weight;
                    r += (color >> 16 & 255) * weight;
                    g += (color >> 8 & 255) * weight;
                    b += (color & 255) * weight;
                    px = nx;
                }
                py = ny;
            }
            if a != 0 {
                pixels[i as usize] = ((a + w * h / 2) / (w * h) << 24)
                    | ((r / a) << 16) | ((g / a) << 8) | (b / a);
            }
            i += 1;
        }
        Self {
            width, height,
            hot_x: (x * width + w / 2) / w,
            hot_y: (y * height + h / 2) / h,
            pixels,
        }
    }

    fn data(&self) -> &[u32] {
        &self.pixels[..(self.width * self.height) as usize]
    }
}

fn sprite(shape: CursorShape, size: u32) -> &'static Sprite {
    macro_rules! variants {
        ($src:ident, $w:ident, $h:ident, $x:ident, $y:ident) => {{
            static SET: [Sprite; 3] = [
                Sprite::new(&$src, $w, $h, $x, $y, 75),
                Sprite::new(&$src, $w, $h, $x, $y, 100),
                Sprite::new(&$src, $w, $h, $x, $y, 150),
            ];
            &SET[size.min(2) as usize]
        }};
    }
    use CursorShape::*;
    match shape {
        Hidden | Transparent => {
            static EMPTY: Sprite = Sprite::new(&[0], 1, 1, 0, 0, 100);
            &EMPTY
        }
        Arrow => variants!(HW_ARROW, HW_ARROW_W, HW_ARROW_H, HW_ARROW_HOT_X, HW_ARROW_HOT_Y),
        ResizeNS => variants!(HW_RESIZE_NS, HW_RESIZE_NS_W, HW_RESIZE_NS_H, HW_RESIZE_NS_HOT_X, HW_RESIZE_NS_HOT_Y),
        ResizeEW => variants!(HW_RESIZE_EW, HW_RESIZE_EW_W, HW_RESIZE_EW_H, HW_RESIZE_EW_HOT_X, HW_RESIZE_EW_HOT_Y),
        ResizeNWSE => variants!(HW_RESIZE_NWSE, HW_RESIZE_NWSE_W, HW_RESIZE_NWSE_H, HW_RESIZE_NWSE_HOT_X, HW_RESIZE_NWSE_HOT_Y),
        ResizeNESW => variants!(HW_RESIZE_NESW, HW_RESIZE_NESW_W, HW_RESIZE_NESW_H, HW_RESIZE_NESW_HOT_X, HW_RESIZE_NESW_HOT_Y),
        Move => variants!(HW_MOVE, HW_MOVE_W, HW_MOVE_H, HW_MOVE_HOT_X, HW_MOVE_HOT_Y),
        DragCopy => variants!(HW_DRAG_COPY, HW_DRAG_COPY_W, HW_DRAG_COPY_H, HW_DRAG_COPY_HOT_X, HW_DRAG_COPY_HOT_Y),
        DragLink => variants!(HW_DRAG_LINK, HW_DRAG_LINK_W, HW_DRAG_LINK_H, HW_DRAG_LINK_HOT_X, HW_DRAG_LINK_HOT_Y),
        DragNoDrop => variants!(HW_DRAG_NODROP, HW_DRAG_NODROP_W, HW_DRAG_NODROP_H, HW_DRAG_NODROP_HOT_X, HW_DRAG_NODROP_HOT_Y),
    }
}

impl Desktop {
    fn cursor_image(&self) -> &'static Sprite {
        sprite(self.current_cursor, self.cursor_size)
    }

    pub(super) fn cursor_rect(&self) -> Rect {
        let s = self.cursor_image();
        Rect::new(self.mouse_x - s.hot_x as i32, self.mouse_y - s.hot_y as i32, s.width, s.height)
    }

    #[cfg(not(test))]
    pub(super) fn cursor_overlay(&self) -> Option<(Rect, &'static [u32])> {
        (!self.compositor.has_hw_cursor()).then(|| (self.cursor_rect(), self.cursor_image().data()))
    }

    pub(super) fn draw_sw_cursor(&mut self) -> Rect {
        let s = self.cursor_image();
        let bounds = self.cursor_rect();
        let rect = bounds.clip_to_screen(self.screen_width, self.screen_height);
        self.prev_cursor_rect = rect;
        let stride = self.compositor.width() as usize;
        let bb = &mut self.compositor.back_buffer;
        for y in rect.y..rect.y + rect.height as i32 {
            for x in rect.x..rect.x + rect.width as i32 {
                let i = (y - bounds.y) as usize * s.width as usize + (x - bounds.x) as usize;
                let dst = y as usize * stride + x as usize;
                bb[dst] = crate::compositor::alpha_blend(s.pixels[i], bb[dst]);
            }
        }
        rect
    }

    pub fn damage_cursor(&mut self) {
        if !self.compositor.has_hw_cursor() {
            self.compositor.add_overlay_damage(self.prev_cursor_rect);
            self.compositor.add_overlay_damage(self.cursor_rect());
        }
    }

    fn define_cursor(&mut self) {
        let s = self.cursor_image();
        self.compositor.define_hw_cursor(s.width, s.height, s.hot_x, s.hot_y, s.data());
    }

    pub fn init_hw_cursor(&mut self) {
        self.current_cursor = CursorShape::Arrow;
        self.define_cursor();
        self.compositor.enable_hw_cursor();
        self.compositor.move_hw_cursor(self.mouse_x, self.mouse_y);
        self.compositor.flush_gpu();
    }

    pub(crate) fn refresh_cursor_size(&mut self) {
        let size = crate::config::cursor_size_index();
        if self.cursor_size != size {
            self.cursor_size = size;
            self.refresh_cursor();
        }
    }

    pub fn set_cursor_shape(&mut self, shape: CursorShape) {
        if self.current_cursor != shape {
            self.current_cursor = shape;
            self.refresh_cursor();
        }
    }

    fn refresh_cursor(&mut self) {
        if !self.compositor.has_hw_cursor() {
            self.damage_cursor();
            return;
        }
        self.define_cursor();
        if self.compositor.outputs.len() >= 2 {
            self.place_cursor_on_its_output();
            return;
        }
        if matches!(self.current_cursor, CursorShape::Hidden | CursorShape::Transparent) {
            // Host-integrated devices can ignore hide commands. Keep a
            // transparent 1x1 pointer active for application-drawn cursors.
            self.compositor.gpu_cmds.push([
                crate::compositor::gpu::GPU_CURSOR_SHOW, 1, 0, 0, 0, 0, 0, 0, 0,
            ]);
            return;
        }
        // Re-assert cursor position after shape change to ensure visibility.
        // Without this, some GPU backends (VirtIO, VMware SVGA) may briefly
        // hide or misplace the cursor during the shape transition.
        // Commands are drained by the caller outside the lock — no flush here.
        self.compositor.move_hw_cursor(self.mouse_x, self.mouse_y);
    }

    /// A new shape always appears on the primary screen first. Move it to the
    /// screen the pointer is on and remove it from the others.
    pub(super) fn place_cursor_on_its_output(&mut self) {
        let (target, x, y) = {
            let o = self.compositor.output_at(self.mouse_x, self.mouse_y);
            (o.id, (self.mouse_x - o.virtual_x).max(0), (self.mouse_y - o.virtual_y).max(0))
        };
        let primary = self.compositor.outputs[0].id;
        let previous = self.last_cursor_output.replace(target).unwrap_or(primary);
        self.compositor.move_hw_cursor_on_output(target, x, y);
        for other in [primary, previous] {
            if other != target {
                self.compositor.set_hw_cursor_visible_on_output(other, false);
            }
        }
        self.compositor.set_hw_cursor_visible_on_output(target, true);
    }

    /// Determine the correct cursor shape from a HitTest result.
    pub(crate) fn cursor_for_hit(&self, hit: super::window::HitTest) -> CursorShape {
        match hit {
            super::window::HitTest::ResizeTop | super::window::HitTest::ResizeBottom => {
                CursorShape::ResizeNS
            }
            super::window::HitTest::ResizeLeft | super::window::HitTest::ResizeRight => {
                CursorShape::ResizeEW
            }
            super::window::HitTest::ResizeTopLeft | super::window::HitTest::ResizeBottomRight => {
                CursorShape::ResizeNWSE
            }
            super::window::HitTest::ResizeTopRight | super::window::HitTest::ResizeBottomLeft => {
                CursorShape::ResizeNESW
            }
            _ => CursorShape::Arrow,
        }
    }
}
