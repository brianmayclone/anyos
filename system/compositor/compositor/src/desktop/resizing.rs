//! How far a window can be made smaller or larger with the mouse.

/// The smallest window in logical pixels: its buttons and part of the title
/// stay in reach. Programs can ask for more.
pub(crate) const LEAST: (u32, u32) = (240, 100);

/// Which end of a window the mouse holds, along one direction.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum End {
    /// Left or top
    Near,
    /// Right or bottom
    Far,
    Neither,
}

/// The new start and length along one direction. A window that is already
/// smaller than `least` does not jump, it only gets no smaller.
pub(crate) fn along(start: i32, length: u32, moved: i32, end: End, least: u32) -> (i32, u32) {
    let least = least.min(length) as i32;
    let far = start + length as i32;
    match end {
        End::Near => {
            let length = (length as i32 - moved).max(least);
            (far - length, length as u32)
        }
        End::Far => (start, (length as i32 + moved).max(least) as u32),
        End::Neither => (start, length),
    }
}

/// What a program asks for, as far as the screen has room for it.
pub(crate) fn least(wanted: u32, usual: u32, room: u32) -> u32 {
    wanted.min(room).max(usual)
}
