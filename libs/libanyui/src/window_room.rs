//! Sizes of windows that do not fit on the screen, in logical pixels. Pure
//! arithmetic, shared with `tests/window_room.rs`.

pub type Size = (u32, u32);

/// Width of a scrollbar with its edges.
pub const BAR: u32 = 12;

/// The part of a window of the size `wanted` that fits into `room`. Where
/// one direction scrolls, the scrollbar goes beside the content if possible.
pub fn view(wanted: Size, room: Size) -> Size {
    let room = (room.0.max(1), room.1.max(1));
    if wanted.0 <= room.0 && wanted.1 <= room.1 {
        return wanted;
    }
    let with_bar = |size: u32, room: u32, scrolls: bool| {
        (if scrolls { size + BAR } else { size }).min(room)
    };
    (
        with_bar(wanted.0, room.0, wanted.1 > room.1),
        with_bar(wanted.1, room.1, wanted.0 > room.0),
    )
}

/// A page below that is shorter than this is no help any more.
const PAGE: u32 = 96;

/// The size `wanted` for a window whose middle scrolls by itself. The rows
/// above and below it, `fixed` in total, then always stay in sight.
pub fn elastic(wanted: Size, fixed: u32) -> Size {
    (wanted.0, wanted.1.min(fixed + PAGE))
}

/// The size of the content in a window of the size `view` that is smaller
/// than `wanted` in at least one direction.
pub fn page(view: Size, wanted: Size) -> Size {
    let along = |view: u32, wanted: u32, bar: bool| {
        wanted.max(view.saturating_sub(if bar { BAR } else { 0 }))
    };
    (
        along(view.0, wanted.0, view.1 < wanted.1),
        along(view.1, wanted.1, view.0 < wanted.0),
    )
}
