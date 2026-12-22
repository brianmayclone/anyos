/// Pointer target across a scrollbar, in logical pixels.
pub const BAR_W: u32 = 8;
/// Padding around scrollbar edges.
pub const BAR_PAD: i32 = 2;
/// Logical space reserved by a visible scrollbar, including its edge padding.
pub const BAR_EXTENT: u32 = BAR_W + (BAR_PAD as u32 * 2);
/// The visible thumb is a slim capsule centred in the pointer target.
pub const THUMB_W: u32 = 6;
