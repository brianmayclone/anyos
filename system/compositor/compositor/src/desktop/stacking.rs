//! Order in which a window and its dialogs come to the front.

use alloc::vec::Vec;

/// Longest supported chain of dialogs that open further dialogs.
const MAX_DEPTH: usize = 16;

/// Owner at the end of the chain, and the number of steps to it.
fn root(windows: &[(u32, u32)], mut id: u32) -> (u32, usize) {
    for depth in 0..MAX_DEPTH {
        match windows.iter().find(|w| w.0 == id) {
            Some(&(_, owner)) if windows.iter().any(|w| w.0 == owner) => id = owner,
            _ => return (id, depth),
        }
    }
    (id, MAX_DEPTH)
}

/// Windows to raise one after the other so that `id` comes to the front.
///
/// `windows` holds (window, owner or 0) from back to front. The result starts
/// with the owner and ends with the dialog on top. Dialogs always stay above
/// their owner; `id` comes last among the dialogs of the same level.
pub fn raise_order(windows: &[(u32, u32)], id: u32) -> Vec<u32> {
    let family = root(windows, id).0;
    let mut order: Vec<(usize, bool, u32)> = windows
        .iter()
        .map(|w| (root(windows, w.0), w.0))
        .filter(|((top, _), _)| *top == family)
        .map(|((_, depth), win)| (depth, win == id, win))
        .collect();
    order.sort_by_key(|w| (w.0, w.1));
    order.into_iter().map(|w| w.2).collect()
}
